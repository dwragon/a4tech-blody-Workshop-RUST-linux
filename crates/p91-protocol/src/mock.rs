//! An in-memory Bloody P91 for tests and for `--dry-run`-style experiments.
//!
//! The mock answers exactly like the captured device: it keeps the 8 pages of
//! the sensitivity block, reports `<checksum of page00>` as the block magic and
//! echoes every write. It also counts writes, which is how the idempotency and
//! dry-run tests prove that nothing was sent.

use std::collections::BTreeMap;

use crate::checksum;
use crate::consts::{backlight, mem, op, session, REPORT_ID};
use crate::frame::Frame;
use crate::hex;
use crate::transport::{Direction, Exchange, Transport, TransportError};

/// Golden `0705` answer from `capture1.txt`.
pub const GOLDEN_PASSPORT: &str = "07050000000000000010e80300240026003e2e15f03f6415000004018e587bb966ff0f4a00005aff263c8a5cfcff020000000000000000000000000000000000";

/// Behavioural mock of the device.
pub struct MockTransport {
    /// Current brightness level.
    pub brightness: u8,
    /// 4-byte magic per block address.
    pub magic: BTreeMap<u8, [u8; 4]>,
    /// Written pages, keyed by `(block, page)`.
    pub pages: BTreeMap<(u8, u8), [u8; mem::PAYLOAD_LEN]>,
    /// Whether a write session is open.
    pub session_open: bool,
    /// Whether the next commit must report a wrong magic (fault injection).
    pub corrupt_next_commit: bool,
    /// Answer to `0705`.
    pub passport: Frame,
    /// Number of `SET_FEATURE` packets seen.
    pub writes: usize,
    /// Opcode of the last `SET_FEATURE`, i.e. the request the device is
    /// currently holding. The real mouse answers a `0705` GET with zeros unless
    /// that request was sent first.
    pub last_set: Option<u16>,
    /// Every exchange, for assertions.
    pub log: Vec<Exchange>,
}

impl Default for MockTransport {
    fn default() -> Self {
        Self {
            brightness: 0,
            magic: BTreeMap::new(),
            pages: BTreeMap::new(),
            session_open: false,
            corrupt_next_commit: false,
            passport: Frame::from_hex(GOLDEN_PASSPORT).expect("golden passport is a valid frame"),
            writes: 0,
            last_set: None,
            log: Vec::new(),
        }
    }
}

impl MockTransport {
    /// Fresh mock in the state the reference captures start from.
    pub fn new() -> Self {
        Self::default()
    }

    /// Magic of the sensitivity block (`0x24`).
    pub fn sensitivity_magic(&self) -> [u8; 4] {
        self.magic.get(&0x24).copied().unwrap_or([0; 4])
    }

    /// Stored `page00` of the sensitivity block, if any.
    pub fn stored_page00(&self) -> Option<[u8; mem::PAYLOAD_LEN]> {
        self.pages.get(&(0x24, 0x00)).copied()
    }

    fn reply_to_read(&self, addr: u8) -> Frame {
        let mut reply = Frame::command(op::MEMORY);
        reply.set_byte(2, mem::SUB_READ);
        reply.set_byte(3, addr);
        reply.set_bytes(8, &mem::BLOCK_MAGIC);
        let magic = self.magic.get(&addr).copied().unwrap_or([0; 4]);
        reply.set_bytes(12, &magic);
        reply
    }

    fn commit(&mut self, addr: u8) {
        if let Some(page00) = self.pages.get(&(addr, 0x00)).copied() {
            let mut magic = checksum::compute(&page00).to_bytes();
            if self.corrupt_next_commit {
                magic[0] ^= 0xff;
                self.corrupt_next_commit = false;
            }
            self.magic.insert(addr, magic);
        }
        self.session_open = false;
    }
}

impl Transport for MockTransport {
    fn set_feature(&mut self, frame: &Frame) -> Result<(), TransportError> {
        self.writes += 1;
        self.last_set = Some(frame.opcode());
        self.note(Direction::Set, frame, None);
        self.apply(frame);
        Ok(())
    }

    fn get_feature(&mut self, frame: &Frame) -> Result<Frame, TransportError> {
        self.writes += 1;
        // Like the real device: a passport GET that was not preceded by the
        // same request answers zeros.
        let reply = if frame.opcode() == op::PASSPORT && self.last_set != Some(op::PASSPORT) {
            blank_frame()
        } else {
            self.apply(frame)
        };
        self.note(Direction::Get, frame, Some(reply));
        Ok(reply)
    }

    fn describe(&self) -> String {
        String::from("mock (in-memory Bloody P91)")
    }
}

impl MockTransport {
    fn note(&mut self, direction: Direction, frame: &Frame, reply: Option<Frame>) {
        self.log.push(Exchange {
            direction,
            request: *frame,
            reply,
            error: None,
        });
    }

    /// Handle one packet and produce the answer.
    fn apply(&mut self, frame: &Frame) -> Frame {
        match frame.opcode() {
            op::PASSPORT => self.passport,
            op::BACKLIGHT => {
                self.brightness = frame.byte(backlight::LEVEL).unwrap_or(0);
                *frame
            }
            op::BACKLIGHT_READ => {
                let mut reply = *frame;
                if frame.byte(2) == Some(backlight::READ_TAG[0])
                    && frame.byte(3) == Some(backlight::READ_TAG[1])
                {
                    reply.set_byte(backlight::LEVEL, self.brightness);
                }
                reply
            }
            op::SESSION => {
                self.session_open = frame.byte(session::STATE) == Some(1);
                *frame
            }
            op::MEMORY => match frame.byte(2) {
                Some(mem::SUB_READ) => self.reply_to_read(frame.byte(3).unwrap_or(0)),
                Some(mem::SUB_WRITE_PAGE) => {
                    let addr = frame.byte(3).unwrap_or(0);
                    let page = frame.byte(4).unwrap_or(0);
                    self.pages.insert((addr, page), frame.payload_array());
                    *frame
                }
                Some(mem::SUB_COMMIT) => {
                    self.commit(frame.byte(3).unwrap_or(0));
                    *frame
                }
                _ => *frame,
            },
            _ => *frame,
        }
    }
}

/// Convenience: an all-zero frame with a report ID, for tests.
pub fn blank_frame() -> Frame {
    let mut frame = Frame::zeroed();
    frame.set_byte(0, REPORT_ID);
    frame.set_byte(1, 0x00);
    frame
}

/// Convenience: hex of a frame.
pub fn frame_hex(frame: &Frame) -> String {
    hex::to_hex(frame.as_bytes())
}
