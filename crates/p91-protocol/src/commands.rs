//! Builders for every packet the tool sends.
//!
//! Each builder reproduces one frame of the Frida log byte for byte; the unit
//! tests compare them against the captures.

use crate::consts::{backlight, calibrate, dpi_live, mem, op, profile_select, session};
use crate::frame::Frame;

/// Errors of the command builders.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CommandError {
    /// Brightness is `0..=3`.
    #[error("brightness level {0} is outside 0..=3 (0 = off)")]
    Brightness(u8),
    /// The profile index must fit into the remaining 7 bits.
    #[error("profile index {0} does not fit the 0x80 flag layout")]
    ProfileIndex(u8),
}

/// `0705` — ask for the device passport.
pub fn passport_request() -> Frame {
    Frame::command(op::PASSPORT)
}

/// `070d` — apply DPI immediately, without writing memory.
pub fn dpi_live_request(mode: u8, axis_a: u8, axis_b: u8, dpi_code: u8) -> Frame {
    let mut frame = Frame::command(op::DPI_LIVE);
    frame.set_byte(dpi_live::FLAGS, dpi_live::DEFAULT_FLAGS);
    frame.set_byte(dpi_live::MODE, mode);
    frame.set_byte(dpi_live::AXIS_A, axis_a);
    frame.set_byte(dpi_live::AXIS_B, axis_b);
    frame.set_byte(dpi_live::DPI, dpi_code);
    frame.set_byte(dpi_live::TRAILER, dpi_live::DEFAULT_TRAILER);
    frame
}

/// `0711 0000 80 000000 [level]` — set backlight brightness.
pub fn backlight_set(level: u8) -> Result<Frame, CommandError> {
    if level > backlight::MAX_LEVEL {
        return Err(CommandError::Brightness(level));
    }
    let mut frame = Frame::command(op::BACKLIGHT);
    frame.set_byte(backlight::WRITE_FLAG, mem::WRITE_FLAG);
    frame.set_byte(backlight::LEVEL, level);
    Ok(frame)
}

/// `0703 06 05` — read brightness; the answer lands in `bytes[8]`.
pub fn backlight_read() -> Frame {
    let mut frame = Frame::command(op::BACKLIGHT_READ);
    frame.set_bytes(2, &backlight::READ_TAG);
    frame
}

/// `0703 06 06` — the widget leaves the brightness page again.
pub fn backlight_read_done() -> Frame {
    let mut frame = Frame::command(op::BACKLIGHT_READ);
    frame.set_bytes(2, &backlight::READ_TAG_DONE);
    frame
}

/// `070c … 06 [80|idx] 01` — select the active profile slot.
pub fn profile_select_request(index: u8) -> Result<Frame, CommandError> {
    if index >= profile_select::SELECT_BIT {
        return Err(CommandError::ProfileIndex(index));
    }
    let mut frame = Frame::command(op::PROFILE);
    frame.set_byte(profile_select::TAG, profile_select::DEFAULT_TAG);
    frame.set_byte(profile_select::ID, profile_select::SELECT_BIT | index);
    frame.set_byte(profile_select::TRAILER, profile_select::DEFAULT_TRAILER);
    Ok(frame)
}

/// `072f 00 [addr]` — read the 4-byte magic of a block.
pub fn memory_read(addr: u8) -> Frame {
    let mut frame = Frame::command(op::MEMORY);
    frame.set_byte(2, mem::SUB_READ);
    frame.set_byte(3, addr);
    frame
}

/// `072f 79 [addr] [page] 80 …` — write one page of a block.
pub fn memory_write_page(addr: u8, page: u8, payload: &[u8; mem::PAYLOAD_LEN]) -> Frame {
    let mut frame = Frame::command(op::MEMORY);
    frame.set_byte(2, mem::SUB_WRITE_PAGE);
    frame.set_byte(3, addr);
    frame.set_byte(4, page);
    frame.set_byte(5, mem::WRITE_FLAG);
    frame.set_bytes(mem::PAYLOAD_OFFSET, payload);
    frame
}

/// `072f 01 [addr] … a4a4` — commit the pages written in the current session.
pub fn memory_commit(addr: u8) -> Frame {
    let mut frame = Frame::command(op::MEMORY);
    frame.set_byte(2, mem::SUB_COMMIT);
    frame.set_byte(3, addr);
    frame.set_bytes(mem::PAYLOAD_OFFSET, &mem::COMMIT_MARKER);
    frame
}

/// `0720 … [01|00]` — open or close the write session.
pub fn session_marker(open: bool) -> Frame {
    let mut frame = Frame::command(op::SESSION);
    frame.set_byte(session::STATE, u8::from(open));
    frame
}

/// `0713 … 80 … 80` — sensor calibration, sent at the end of every Apply.
pub fn calibrate_request() -> Frame {
    let mut frame = Frame::command(op::CALIBRATE);
    frame.set_byte(calibrate::FLAG, calibrate::VALUE);
    frame.set_byte(calibrate::TAIL, calibrate::VALUE);
    frame
}
