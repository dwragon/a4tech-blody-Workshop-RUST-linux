//! `page00` of the sensitivity block plus the static pages that always travel
//! with it.
//!
//! The four pages `10/20/30/40..70` are byte-identical in all 16 transactions
//! of the sweep and in all 6 captures, so they are replayed verbatim — exactly
//! what the Windows driver does. Only `page00` is computed.

use crate::checksum::{self, Checksum};
use crate::consts::{mem, page00};

/// Typed view of `page00` (frame offsets `8..40`, the rest is zero).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Page00 {
    /// `[16..18]` — constant `4` in every capture.
    pub flags: u16,
    /// `[18..20]` — DPI mode index (0-based).
    pub mode: u16,
    /// `[20..22]` — unknown, mirrors `070d[10]`.
    pub axis_a: u16,
    /// `[22..24]` — unknown, mirrors `070d[11]`.
    pub axis_b: u16,
    /// `[24..25]` — applied DPI code (see [`crate::dpi`]).
    pub dpi_code: u8,
    /// `[26..40]` — constant words.
    pub tail: [u16; page00::TAIL_WORDS],
}

/// Errors of the page codec.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PageError {
    /// The DPI word had a non-zero high byte — the layout would not be reproduced.
    #[error("page00 dpi word has a non-zero high byte ({0:#04x}); refusing to guess")]
    DpiHighByte(u8),
}

impl Default for Page00 {
    fn default() -> Self {
        Self {
            flags: page00::DEFAULT_FLAGS,
            mode: 0,
            axis_a: page00::DEFAULT_AXIS,
            axis_b: page00::DEFAULT_AXIS,
            dpi_code: 0x08, // 400 DPI, the value used by every reference capture
            tail: page00::DEFAULT_TAIL,
        }
    }
}

impl Page00 {
    /// Build a page for a given DPI code with defaults everywhere else.
    pub fn with_dpi_code(dpi_code: u8) -> Self {
        Self {
            dpi_code,
            ..Self::default()
        }
    }

    /// Serialize to the 56-byte payload, sealing the checksum.
    pub fn encode(&self) -> [u8; mem::PAYLOAD_LEN] {
        let mut payload = [0u8; mem::PAYLOAD_LEN];
        payload[..4].copy_from_slice(&mem::PAGE_PLACEHOLDER);
        payload[8..10].copy_from_slice(&self.flags.to_le_bytes());
        payload[10..12].copy_from_slice(&self.mode.to_le_bytes());
        payload[12..14].copy_from_slice(&self.axis_a.to_le_bytes());
        payload[14..16].copy_from_slice(&self.axis_b.to_le_bytes());
        payload[16] = self.dpi_code;
        payload[17] = 0;
        for (index, word) in self.tail.iter().enumerate() {
            let offset = 18 + index * 2;
            payload[offset..offset + 2].copy_from_slice(&word.to_le_bytes());
        }
        let sum = checksum::compute(&payload);
        payload[4..8].copy_from_slice(&sum.to_bytes());
        payload
    }

    /// Parse a payload back into a typed page.
    pub fn decode(payload: &[u8; mem::PAYLOAD_LEN]) -> Result<Self, PageError> {
        if payload[17] != 0 {
            return Err(PageError::DpiHighByte(payload[17]));
        }
        let mut tail = [0u16; page00::TAIL_WORDS];
        for (index, word) in tail.iter_mut().enumerate() {
            let offset = 18 + index * 2;
            *word = u16::from_le_bytes([payload[offset], payload[offset + 1]]);
        }
        Ok(Self {
            flags: u16::from_le_bytes([payload[8], payload[9]]),
            mode: u16::from_le_bytes([payload[10], payload[11]]),
            axis_a: u16::from_le_bytes([payload[12], payload[13]]),
            axis_b: u16::from_le_bytes([payload[14], payload[15]]),
            dpi_code: payload[16],
            tail,
        })
    }

    /// Checksum of this page — also the "magic" the device reports back for the
    /// block, which is what `verify` compares against.
    pub fn checksum(&self) -> Checksum {
        checksum::compute(&self.encode())
    }

    /// The four magic bytes in wire order.
    pub fn magic(&self) -> [u8; 4] {
        self.checksum().to_bytes()
    }
}

/// Checksum stored in a raw payload (no recomputation).
pub fn stored_checksum(payload: &[u8; mem::PAYLOAD_LEN]) -> Checksum {
    Checksum::from_bytes([payload[4], payload[5], payload[6], payload[7]])
}

/// Page `0x10` — identical in every capture.
pub const PAGE_10: [u8; mem::PAYLOAD_LEN] = [
    0x40, 0x00, 0x2e, 0x00, 0x66, 0x00, 0x66, 0x00, 0x73, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// Page `0x20` — identical in every capture.
pub const PAGE_20: [u8; mem::PAYLOAD_LEN] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0x00, 0x40, 0x00, 0x40, 0x01, 0x40, 0x03,
    0x40, 0x04, 0x40, 0x05, 0x40, 0x06, 0x40, 0x07, 0x40, 0x08, 0x40, 0x09, 0x40, 0x0b, 0x40, 0x0c,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// Page `0x30` — identical in every capture.
pub const PAGE_30: [u8; mem::PAYLOAD_LEN] = [
    0x40, 0x0d, 0x40, 0x0e, 0x40, 0x0f, 0x40, 0x10, 0x40, 0x12, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// An all-zero page — `0x40..0x70` are written as zeros in every capture.
pub const BLANK_PAGE: [u8; mem::PAYLOAD_LEN] = [0u8; mem::PAYLOAD_LEN];

/// Static payload of a page that never changes, `None` for `page00`.
pub fn static_page(page: u8) -> Option<[u8; mem::PAYLOAD_LEN]> {
    match page {
        0x10 => Some(PAGE_10),
        0x20 => Some(PAGE_20),
        0x30 => Some(PAGE_30),
        0x40 | 0x50 | 0x60 | 0x70 => Some(BLANK_PAGE),
        _ => None,
    }
}

/// The full set of 8 pages written by one Apply transaction.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct PageSet {
    /// Computed page.
    pub page00: Page00,
}

impl PageSet {
    /// Wrap a `page00`.
    pub fn new(page00: Page00) -> Self {
        Self { page00 }
    }

    /// `(page, payload)` pairs in wire order.
    pub fn pages(&self) -> [(u8, [u8; mem::PAYLOAD_LEN]); mem::PAGE_COUNT] {
        let mut out = [(0u8, BLANK_PAGE); mem::PAGE_COUNT];
        for (index, page) in mem::PAGES.iter().enumerate() {
            let payload = if *page == 0x00 {
                self.page00.encode()
            } else {
                static_page(*page).unwrap_or(BLANK_PAGE)
            };
            out[index] = (*page, payload);
        }
        out
    }

    /// Magic the device must report after a successful commit.
    pub fn magic(&self) -> [u8; 4] {
        self.page00.magic()
    }
}
