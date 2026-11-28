//! Hex helpers shared by the frame and checksum codecs.

/// Errors of the hex codec.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum HexError {
    /// Odd number of hex digits.
    #[error("odd number of hex digits")]
    OddLength,
    /// A character that is not a hex digit.
    #[error("invalid hex digit {0:?}")]
    BadDigit(char),
    /// Wrong number of bytes.
    #[error("expected {expected} bytes, got {got}")]
    BadLength {
        /// Expected byte count.
        expected: usize,
        /// Actual byte count.
        got: usize,
    },
}

/// Encode bytes as lower-case hex without separators.
pub fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Decode hex; `0x` prefixes, spaces, `:`, `_`, `,` and `-` are ignored.
pub fn from_hex(s: &str) -> Result<Vec<u8>, HexError> {
    let mut digits = Vec::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' | '\r' | ':' | '_' | '-' | ',' => continue,
            '0' if matches!(chars.peek(), Some('x') | Some('X')) => {
                chars.next();
                continue;
            }
            _ => {}
        }
        let value = c.to_digit(16).ok_or(HexError::BadDigit(c))? as u8;
        digits.push(value);
    }
    if digits.len() % 2 != 0 {
        return Err(HexError::OddLength);
    }
    Ok(digits.chunks_exact(2).map(|p| (p[0] << 4) | p[1]).collect())
}
