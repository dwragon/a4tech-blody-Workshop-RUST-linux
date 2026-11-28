//! One 64-byte vendor HID frame: the only unit that ever reaches the device.

use std::fmt;

use crate::consts::{mem, PACKET_LEN, REPORT_ID};
use crate::hex::{self, HexError};

/// A single 64-byte vendor packet, report ID included as `bytes[0]`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Frame([u8; PACKET_LEN]);

/// Errors of the frame codec.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FrameError {
    /// Broken hex input.
    #[error(transparent)]
    Hex(#[from] HexError),
    /// Wrong length.
    #[error("expected a {PACKET_LEN}-byte frame, got {0} bytes")]
    BadLength(usize),
    /// The packet does not start with the vendor report ID.
    #[error("frame does not start with the vendor report id {REPORT_ID:#04x} (got {0:#04x})")]
    BadReportId(u8),
}

impl Frame {
    /// All-zero frame (no report ID) — used as a scratch buffer.
    pub const fn zeroed() -> Self {
        Self([0u8; PACKET_LEN])
    }

    /// Wrap an existing packet without validation.
    pub const fn new(bytes: [u8; PACKET_LEN]) -> Self {
        Self(bytes)
    }

    /// Build an empty command frame for `opcode` (e.g. `0x0705`), which goes on
    /// the wire big-endian (`07 05`).
    pub fn command(opcode: u16) -> Self {
        let mut frame = Self::zeroed();
        frame.set_byte(0, (opcode >> 8) as u8);
        frame.set_byte(1, opcode as u8);
        frame
    }

    /// Wrap a slice, checking length and report ID.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, FrameError> {
        if bytes.len() != PACKET_LEN {
            return Err(FrameError::BadLength(bytes.len()));
        }
        if bytes[0] != REPORT_ID {
            return Err(FrameError::BadReportId(bytes[0]));
        }
        let mut frame = Self::zeroed();
        frame.0.copy_from_slice(bytes);
        Ok(frame)
    }

    /// Parse a 128-digit hex string (separators are ignored).
    pub fn from_hex(s: &str) -> Result<Self, FrameError> {
        Self::from_slice(&hex::from_hex(s)?)
    }

    /// Raw bytes.
    pub fn as_bytes(&self) -> &[u8; PACKET_LEN] {
        &self.0
    }

    /// Raw bytes, mutable.
    pub fn as_mut_bytes(&mut self) -> &mut [u8; PACKET_LEN] {
        &mut self.0
    }

    /// `(bytes[0] << 8) | bytes[1]`, i.e. `0x0705` for the passport request.
    pub fn opcode(&self) -> u16 {
        u16::from_be_bytes([self.0[0], self.0[1]])
    }

    /// Byte at `offset`, `None` when out of range.
    pub fn byte(&self, offset: usize) -> Option<u8> {
        self.0.get(offset).copied()
    }

    /// Write a byte.
    pub fn set_byte(&mut self, offset: usize, value: u8) {
        self.0[offset] = value;
    }

    /// LE `u16` at `offset`.
    pub fn u16_at(&self, offset: usize) -> u16 {
        u16::from_le_bytes([self.0[offset], self.0[offset + 1]])
    }

    /// Write a LE `u16`.
    pub fn set_u16_at(&mut self, offset: usize, value: u16) {
        self.0[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    /// Copy `bytes` into the frame at `offset`.
    pub fn set_bytes(&mut self, offset: usize, bytes: &[u8]) {
        self.0[offset..offset + bytes.len()].copy_from_slice(bytes);
    }

    /// `bytes[8..64]` — the payload of a page write.
    pub fn payload(&self) -> &[u8] {
        &self.0[mem::PAYLOAD_OFFSET..]
    }

    /// `bytes[8..64]` as an array.
    pub fn payload_array(&self) -> [u8; mem::PAYLOAD_LEN] {
        let mut out = [0u8; mem::PAYLOAD_LEN];
        out.copy_from_slice(self.payload());
        out
    }

    /// True when the whole frame is zero.
    pub fn is_zero(&self) -> bool {
        self.0.iter().all(|&b| b == 0)
    }

    /// Lower-case hex, the format used by the Frida log.
    pub fn to_hex(&self) -> String {
        hex::to_hex(&self.0)
    }
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Frame({}", self.to_hex())?;
        write!(f, ")")
    }
}

impl fmt::Display for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}
