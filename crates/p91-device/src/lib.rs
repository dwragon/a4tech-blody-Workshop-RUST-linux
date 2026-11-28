//! Device layer: typed state, transactions, verification.
//!
//! This is the API the UI layers are supposed to use. It never exposes raw
//! bytes: everything is typed, validated on the way in and verified on the way
//! out.
//!
//! ```no_run
//! use p91_device::{ApplyOptions, Mouse, MouseState, Sensitivity};
//! use p91_protocol::hid;
//!
//! let transport = hid::open(None).unwrap();
//! let mut mouse = Mouse::attach(transport).unwrap();
//! let mut state = MouseState::default();
//! state.sensitivity = Sensitivity::with_dpi(1600);
//! mouse.apply(&state, &ApplyOptions::default()).unwrap();
//! ```
#![warn(missing_docs)]

pub mod error;
pub mod passport;
pub mod state;
pub mod usb;

use p91_protocol::commands;
use p91_protocol::consts::{backlight, mem, op};
use p91_protocol::hex::to_hex;
use p91_protocol::page::PageSet;
use p91_protocol::transaction::{Direction, Transaction};
use p91_protocol::{Frame, Transport};

use std::time::Duration;

/// How many times a request/answer pair is retried before the (possibly stale)
/// answer is handed to the caller.
///
/// The real device occasionally answers a `GET_FEATURE` with an empty or stale
/// buffer — observed on Windows as all zeros in reply to `072f 00 24`, and once
/// as `072f 00 65`. Re-sending the request always produced a good answer.
const READ_ATTEMPTS: usize = 4;
/// Pause between the attempts. The vendor tool spends milliseconds per packet
/// (every `IOCTL` costs ~7 ms), while our packets follow each other in
/// microseconds, so the device needs a moment to prepare the new answer.
const READ_RETRY_DELAY: Duration = Duration::from_millis(10);

/// Does `reply` echo `request` **and** carry data, i.e. is it really the answer
/// to that request?
fn looks_like_answer(request: &Frame, reply: &Frame) -> bool {
    if reply.opcode() != request.opcode() {
        return false;
    }
    match request.opcode() {
        // `072f 00 [addr]`: the answer repeats the address and starts with the
        // `a4a4 ffff` block header. Without the header the device has not
        // prepared the answer yet (all zeros are a "not ready", not "empty").
        op::MEMORY => {
            reply.byte(2) == request.byte(2)
                && reply.byte(3) == request.byte(3)
                && reply.byte(8) == Some(mem::BLOCK_MAGIC[0])
                && reply.byte(9) == Some(mem::BLOCK_MAGIC[1])
        }
        // `0703 06 05` repeats the tag; the level itself may legitimately be 0.
        op::BACKLIGHT_READ => reply.byte(2) == request.byte(2) && reply.byte(3) == request.byte(3),
        // `0705` answers a full passport; a blank one means "not answered".
        _ => !reply.is_zero(),
    }
}

/// SET + GET with retries — the only way reads are issued.
///
/// Returns the last answer even when none of the attempts looked right, so the
/// caller keeps full control over how a broken answer is reported (a blank
/// passport is a valid device state, a broken magic is an error).
fn request<T: Transport>(transport: &mut T, frame: &Frame) -> Result<Frame, DeviceError> {
    let mut reply = Frame::zeroed();
    for attempt in 0..READ_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(READ_RETRY_DELAY);
        }
        transport.set_feature(frame)?;
        reply = transport.get_feature(frame)?;
        if looks_like_answer(frame, &reply) {
            break;
        }
    }
    Ok(reply)
}

pub use error::DeviceError;
pub use passport::Passport;
pub use state::{MouseState, Sensitivity, FIRST_PROFILE, LAST_PROFILE, PROFILE_SLOTS};

/// Options of one Apply.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ApplyOptions {
    /// Write the settings into the mouse's own memory (`false` turns the call
    /// into a plain "apply now").
    pub persist: bool,
    /// Read the magic back after the commit and compare.
    pub verify: bool,
    /// Skip the whole transaction when the stored magic already matches.
    pub skip_if_equal: bool,
    /// Ignore a blank passport (dangerous, for recovery only).
    pub force: bool,
}

impl Default for ApplyOptions {
    fn default() -> Self {
        Self {
            persist: true,
            verify: true,
            skip_if_equal: true,
            force: false,
        }
    }
}

impl ApplyOptions {
    /// "Apply now": change the live DPI, do not touch the memory.
    pub fn live_only() -> Self {
        Self {
            persist: false,
            ..Self::default()
        }
    }
}

/// What an Apply actually did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ApplyOutcome {
    /// The transaction ran.
    Applied {
        /// Magic the block holds (or must hold) afterwards.
        magic: [u8; 4],
        /// Was the value read back and compared?
        verified: bool,
    },
    /// The block already had exactly this configuration.
    AlreadyApplied {
        /// Magic that matched.
        magic: [u8; 4],
    },
    /// Only the live DPI was changed.
    LiveOnly,
}

impl ApplyOutcome {
    /// Magic as hex, for logs and `--json`.
    pub fn magic_hex(&self) -> Option<String> {
        match self {
            Self::Applied { magic, .. } | Self::AlreadyApplied { magic } => Some(to_hex(magic)),
            Self::LiveOnly => None,
        }
    }
}

/// A connected mouse plus its passport.
pub struct Mouse<T: Transport> {
    transport: T,
    passport: Passport,
}

impl<T: Transport> Mouse<T> {
    /// Identify the device and keep the transport for later calls.
    pub fn attach(mut transport: T) -> Result<Self, DeviceError> {
        let passport_request = commands::passport_request();
        // The device answers only a request it has actually received: the
        // vendor log always shows `Q` (`HidD_SetFeature`) followed by
        // `GET_FEATURE` in the same 64-byte buffer. A bare GET answers zeros.
        let reply = request(&mut transport, &passport_request)?;
        let passport = Passport::parse(&reply);
        Ok(Self {
            transport,
            passport,
        })
    }

    /// Passport of the attached device.
    pub fn passport(&self) -> &Passport {
        &self.passport
    }

    /// Borrow the transport (for logging or tests).
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Borrow the transport mutably.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Give the transport back.
    pub fn into_transport(self) -> T {
        self.transport
    }

    fn ensure_writable(&self, force: bool) -> Result<(), DeviceError> {
        if !force && self.passport.is_blank() {
            return Err(DeviceError::NotInitialized);
        }
        if !self.passport.has_valid_blocks() {
            return Err(DeviceError::Unsupported(
                "passport does not carry a sensitivity block address".to_owned(),
            ));
        }
        Ok(())
    }

    /// Read the backlight level from the mouse.
    pub fn read_brightness(&mut self) -> Result<u8, DeviceError> {
        let read = commands::backlight_read();
        let reply = request(&mut self.transport, &read)?;
        self.transport
            .set_feature(&commands::backlight_read_done())?;
        reply
            .byte(backlight::LEVEL)
            .ok_or_else(|| DeviceError::unexpected("0703 06 05", &reply))
    }

    /// Set the backlight level (`0..=3`); the `0x80` flag makes it persistent.
    pub fn set_brightness(&mut self, level: u8) -> Result<(), DeviceError> {
        let frame = commands::backlight_set(level)
            .map_err(|error| DeviceError::Unsupported(error.to_string()))?;
        self.transport.set_feature(&frame)?;
        Ok(())
    }

    /// Switch the active profile slot (`0` = profile 1).
    pub fn select_profile(&mut self, index: u8) -> Result<(), DeviceError> {
        if index > LAST_PROFILE {
            return Err(DeviceError::Unsupported(format!(
                "profile {index} is outside {FIRST_PROFILE}..={LAST_PROFILE}"
            )));
        }
        let frame = commands::profile_select_request(index)
            .map_err(|error| DeviceError::Unsupported(error.to_string()))?;
        self.transport.set_feature(&frame)?;
        Ok(())
    }

    /// Read the 4-byte magic of a block.
    pub fn read_magic(&mut self, block: u8) -> Result<[u8; 4], DeviceError> {
        let frame = commands::memory_read(block);
        let reply = request(&mut self.transport, &frame)?;
        if reply.byte(8) != Some(mem::BLOCK_MAGIC[0]) || reply.byte(9) != Some(mem::BLOCK_MAGIC[1])
        {
            return Err(DeviceError::unexpected("072f 00", &reply));
        }
        let bytes = reply.as_bytes();
        Ok([bytes[12], bytes[13], bytes[14], bytes[15]])
    }
}

impl<T: Transport> Mouse<T> {
    /// Execute a prepared transaction, step by step.
    pub fn run(&mut self, transaction: &Transaction) -> Result<(), DeviceError> {
        for step in &transaction.steps {
            match step.direction {
                Direction::Set => self.transport.set_feature(&step.frame)?,
                Direction::Get => {
                    self.transport.get_feature(&step.frame)?;
                }
            }
        }
        Ok(())
    }

    /// Change the live DPI without touching the memory ("Apply now").
    pub fn set_live_dpi(&mut self, state: &MouseState) -> Result<(), DeviceError> {
        state.sensitivity.validate()?;
        let page = state.sensitivity.to_page00()?;
        let frame = p91_protocol::transaction::live_dpi_frame(&page);
        self.transport.set_feature(&frame)?;
        Ok(())
    }

    /// The main operation: one atomic transaction.
    ///
    /// * `persist = false` → only `070d`, nothing is stored;
    /// * `skip_if_equal` → the transaction is skipped when the block already
    ///   holds exactly this configuration (idempotency);
    /// * `verify` → the magic is read back after the commit and compared.
    pub fn apply(
        &mut self,
        state: &MouseState,
        options: &ApplyOptions,
    ) -> Result<ApplyOutcome, DeviceError> {
        state.validate()?;
        self.ensure_writable(options.force)?;

        if !options.persist {
            self.set_live_dpi(state)?;
            return Ok(ApplyOutcome::LiveOnly);
        }

        let pages = PageSet::new(state.sensitivity.to_page00()?);
        let transaction = Transaction::apply(self.passport.sensitivity_block, pages);
        let expected = transaction.expected_magic();

        if options.skip_if_equal {
            let current = self.read_magic(transaction.block_addr)?;
            if current == expected {
                return Ok(ApplyOutcome::AlreadyApplied { magic: current });
            }
        }

        self.run(&transaction)?;

        if options.verify {
            let got = self.read_magic(transaction.block_addr)?;
            if got != expected {
                return Err(DeviceError::VerifyFailed {
                    expected: to_hex(&expected),
                    got: to_hex(&got),
                });
            }
        }

        Ok(ApplyOutcome::Applied {
            magic: expected,
            verified: options.verify,
        })
    }

    /// Restore a byte-for-byte page dump.
    pub fn write_pages(
        &mut self,
        pages: [(u8, [u8; mem::PAYLOAD_LEN]); mem::PAGE_COUNT],
    ) -> Result<(), DeviceError> {
        self.ensure_writable(false)?;
        let transaction = Transaction::write_pages(self.passport.sensitivity_block, pages);
        self.run(&transaction)
    }

    // Experiment #1 from the reverse journal — closed, do not re-add.
    //
    // `072f 79 [addr] [page] 00 …` (write flag cleared) does *not* read a page
    // back: the device treats `072f 79` as a page write and stores the zero
    // payload. Verified on hardware — the packet blanked `page00` of the
    // sensitivity block (its magic stopped reading back) and the block had to
    // be rebuilt with a full `Mouse::apply`. Page reads are unsupported, so the
    // API was removed instead of being left as a trap. See `docs/protocol.md`.

    /// Raw escape hatch used by `p91mouse raw` and the debug tab.
    ///
    /// Commands that are known to answer (`0705`, `0703`, `0720`, `072f 00`) are
    /// sent as SET+GET, everything else as a plain SET.
    pub fn exchange(&mut self, frame: Frame) -> Result<Option<Frame>, DeviceError> {
        let expects_answer = match frame.opcode() {
            op::PASSPORT | op::BACKLIGHT_READ | op::SESSION => true,
            op::MEMORY => frame.byte(2) == Some(mem::SUB_READ),
            _ => false,
        };
        if !expects_answer {
            self.transport.set_feature(&frame)?;
            return Ok(None);
        }
        self.transport.set_feature(&frame)?;
        Ok(Some(self.transport.get_feature(&frame)?))
    }
}
