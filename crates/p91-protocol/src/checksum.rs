//! Page-00 checksum, a.k.a. the "block magic" of the sensitivity block.
//!
//! Fully reversed (see `mouse reverse.md` §5). It is **not** a hash but a pair
//! of weighted 16-bit sums over the little-endian words of the page payload:
//!
//! ```text
//! A = 37814 + Σ word
//! B =  2560 + Σ (i × word)      i = (frame_offset − 8) / 2 = payload_index / 2
//! ```
//!
//! summed over frame offsets `16..=62`, everything modulo 65536.
//! `37814` (`0x93B6`) and `2560` (`0x0A00`) are the contribution of the static
//! pages `10/20/30`: `431 + 17607 + 19776 = 37814`.

use crate::consts::{mem, page00};
use crate::hex::{from_hex, to_hex, HexError};

/// Contribution of the static pages to `A`.
pub const BASE_A: u32 = 37_814;
/// Contribution of the static pages to `B`.
pub const BASE_B: u32 = 2_560;

/// First payload index that participates in the sums (frame offset 16).
const FIRST_WORD: usize = page00::FLAGS - mem::PAYLOAD_OFFSET;

/// The two sums, stored as `[A_lo, A_hi, B_lo, B_hi]` at `page00[12..16]`.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Checksum {
    /// First sum.
    pub a: u16,
    /// Second (position-weighted) sum.
    pub b: u16,
}

impl Checksum {
    /// Pair of sums.
    pub const fn new(a: u16, b: u16) -> Self {
        Self { a, b }
    }

    /// `[A_lo, A_hi, B_lo, B_hi]`.
    pub fn to_bytes(self) -> [u8; 4] {
        let [a0, a1] = self.a.to_le_bytes();
        let [b0, b1] = self.b.to_le_bytes();
        [a0, a1, b0, b1]
    }

    /// Parse `[A_lo, A_hi, B_lo, B_hi]`.
    pub fn from_bytes(bytes: [u8; 4]) -> Self {
        Self {
            a: u16::from_le_bytes([bytes[0], bytes[1]]),
            b: u16::from_le_bytes([bytes[2], bytes[3]]),
        }
    }

    /// Lower-case hex in wire order, e.g. `c195711f` (what the vendor log calls
    /// the "magic").
    pub fn to_hex(self) -> String {
        to_hex(&self.to_bytes())
    }

    /// Parse hex in wire order (`c195711f`, separators allowed).
    pub fn from_hex(s: &str) -> Result<Self, HexError> {
        let bytes = from_hex(s)?;
        if bytes.len() != 4 {
            return Err(HexError::BadLength {
                expected: 4,
                got: bytes.len(),
            });
        }
        Ok(Self::from_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
}

impl std::fmt::Debug for Checksum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Checksum({:04x} {:04x})", self.a, self.b)
    }
}

/// Compute the pair of sums over a whole 56-byte page payload.
pub fn compute(payload: &[u8; mem::PAYLOAD_LEN]) -> Checksum {
    let mut a = BASE_A;
    let mut b = BASE_B;
    let mut idx = FIRST_WORD;
    while idx + 1 < mem::PAYLOAD_LEN {
        let word = u16::from_le_bytes([payload[idx], payload[idx + 1]]) as u32;
        let i = (idx / 2) as u32;
        a += word;
        b += i * word;
        idx += 2;
    }
    Checksum {
        a: (a & 0xffff) as u16,
        b: (b & 0xffff) as u16,
    }
}

/// Incremental form used by read-modify-write: update an existing checksum with
/// only the words that changed, without knowing [`BASE_A`]/[`BASE_B`].
pub fn update(
    prev: Checksum,
    old: &[u8; mem::PAYLOAD_LEN],
    new: &[u8; mem::PAYLOAD_LEN],
) -> Checksum {
    let mut a = prev.a as i32;
    let mut b = prev.b as i32;
    let mut idx = FIRST_WORD;
    while idx + 1 < mem::PAYLOAD_LEN {
        let before = u16::from_le_bytes([old[idx], old[idx + 1]]) as i32;
        let after = u16::from_le_bytes([new[idx], new[idx + 1]]) as i32;
        let delta = after - before;
        if delta != 0 {
            let i = (idx / 2) as i32;
            a += delta;
            b += i * delta;
        }
        idx += 2;
    }
    Checksum {
        a: (a as u32 & 0xffff) as u16,
        b: (b as u32 & 0xffff) as u16,
    }
}
