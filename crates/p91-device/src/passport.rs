//! The `0705` passport: addresses, poll rate and Mouse ID.

use p91_protocol::consts::passport;
use p91_protocol::{Frame, PACKET_LEN};

/// Parsed `0705` answer.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Passport {
    /// Poll rate in Hz (1000 on the reversed unit).
    pub poll_rate_hz: u16,
    /// Address of the sensitivity block — **never hard-code it**, the P91 uses
    /// `0x24`, while `0x2a` (P85/P93) is baked into the C driver.
    pub sensitivity_block: u8,
    /// Address of the second block, the one that reacts to profile switches.
    pub profile_block: u8,
    /// Mouse ID in display order, e.g. `[0xB9, 0x7B, 0x58, 0x8E]`.
    pub mouse_id: [u8; 4],
    /// Raw answer, kept for `--json` and bug reports.
    pub raw: Frame,
}

impl Passport {
    /// Parse an answer; never fails, a malformed answer simply looks blank.
    pub fn parse(frame: &Frame) -> Self {
        let bytes = frame.as_bytes();
        let mut mouse_id = [0u8; 4];
        for (index, slot) in mouse_id.iter_mut().enumerate() {
            // The ID is sent little-endian and printed reversed.
            *slot = bytes[passport::MOUSE_ID + passport::MOUSE_ID_LEN - 1 - index];
        }
        Self {
            poll_rate_hz: u16::from_le_bytes([
                bytes[passport::POLL_RATE],
                bytes[passport::POLL_RATE + 1],
            ]),
            sensitivity_block: bytes[passport::SENS_BLOCK],
            profile_block: bytes[passport::PROFILE_BLOCK],
            mouse_id,
            raw: *frame,
        }
    }

    /// `B97B588E` — the value printed by Bloody WorkShop.
    pub fn mouse_id_hex(&self) -> String {
        self.mouse_id
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect()
    }

    /// Does this look like a device that has never been configured?
    pub fn is_blank(&self) -> bool {
        self.poll_rate_hz == 0 && self.mouse_id == [0u8; 4]
    }

    /// True when the address fields are usable.
    pub fn has_valid_blocks(&self) -> bool {
        self.sensitivity_block != 0 && self.sensitivity_block < PACKET_LEN as u8
    }
}

impl Default for Passport {
    fn default() -> Self {
        Self::parse(&Frame::zeroed())
    }
}
