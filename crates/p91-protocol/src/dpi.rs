//! Mapping between DPI values and their one-byte on-wire code.
//!
//! The vendor driver computes `code = 3x + 2y + 1` with `x = ⌊(n+1)/3⌋`,
//! `y = n − x − 1`, `n = DPI/100`, which is equivalent to
//! `code = 2n − 1 + ⌊(n+1)/3⌋` (steps of 3, 2, 2, 3, 2, 2, …).
//!
//! 13 of 15 captured points match that formula exactly. Two points
//! (`3200 → 0x49`, `5000 → 0x73`) are **one below** the formula — exactly the
//! kind of firmware quirk the C++ driver papers over with hard-coded fixes.
//! Therefore the table below is treated as the source of truth and the formula
//! is only used to extrapolate values nobody captured yet.

/// Lowest supported DPI.
pub const MIN_DPI: u16 = 100;
/// Highest DPI accepted by the CLI (sensor datasheet range).
pub const MAX_DPI: u16 = 8_000;
/// DPI granularity.
pub const DPI_STEP: u16 = 100;
/// Highest DPI value confirmed by a capture.
pub const CONFIRMED_MAX_DPI: u16 = 5_000;

/// `(dpi, code)` pairs taken from the captures (`capture*.txt`, sweep 100–5000).
pub const CONFIRMED: &[(u16, u8)] = &[
    (100, 0x01),
    (200, 0x04),
    (300, 0x06),
    (400, 0x08),
    (500, 0x0b),
    (800, 0x12),
    (1000, 0x16),
    (1200, 0x1b),
    (1600, 0x24),
    (2000, 0x2e),
    (2400, 0x37),
    (2800, 0x40),
    (3200, 0x49),
    (4000, 0x5c),
    (5000, 0x73),
];

/// Points where the real mapping deviates from the formula by −1.
const EXCEPTIONS: &[(u16, u8)] = &[(3200, 0x49), (5000, 0x73)];

/// Errors of the DPI mapping.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DpiError {
    /// Outside `MIN_DPI..=MAX_DPI`.
    #[error("DPI {0} is outside the supported range {min}..={max}", min = MIN_DPI, max = MAX_DPI)]
    OutOfRange(u16),
    /// Not a multiple of [`DPI_STEP`].
    #[error("DPI {0} is not a multiple of {DPI_STEP}")]
    NotStepped(u16),
    /// Wire code that no known DPI value maps to.
    #[error("wire DPI code 0x{0:02x} is not mapped to any DPI value")]
    UnknownCode(u8),
}

/// The plain formula, unclamped: `2n − 1 + ⌊(n+1)/3⌋`.
pub fn formula_code(dpi: u16) -> u16 {
    let n = dpi / DPI_STEP;
    let x = (n + 1) / 3;
    2 * n - 1 + x
}

/// DPI → wire code. Uses the captured table first, the formula otherwise.
pub fn dpi_to_code(dpi: u16) -> Result<u8, DpiError> {
    if !(MIN_DPI..=MAX_DPI).contains(&dpi) {
        return Err(DpiError::OutOfRange(dpi));
    }
    if dpi % DPI_STEP != 0 {
        return Err(DpiError::NotStepped(dpi));
    }
    if let Some(&(_, code)) = CONFIRMED.iter().find(|(known, _)| *known == dpi) {
        return Ok(code);
    }
    if let Some(&(_, code)) = EXCEPTIONS.iter().find(|(known, _)| *known == dpi) {
        return Ok(code);
    }
    Ok(formula_code(dpi) as u8)
}

/// Wire code → DPI.
pub fn code_to_dpi(code: u8) -> Result<u16, DpiError> {
    if let Some(&(dpi, _)) = CONFIRMED.iter().find(|(_, known)| *known == code) {
        return Ok(dpi);
    }
    let mut dpi = MIN_DPI;
    while dpi <= MAX_DPI {
        if dpi_to_code(dpi) == Ok(code) {
            return Ok(dpi);
        }
        dpi += DPI_STEP;
    }
    Err(DpiError::UnknownCode(code))
}

/// Was this exact DPI value seen in the captures?
pub fn is_confirmed(dpi: u16) -> bool {
    CONFIRMED.iter().any(|(known, _)| *known == dpi)
}

/// Nearest DPI that was confirmed by a capture (used for UI hints).
pub fn nearest_confirmed(dpi: u16) -> u16 {
    let mut best = CONFIRMED[0].0;
    let mut best_distance = best.abs_diff(dpi);
    for &(known, _) in CONFIRMED {
        let distance = known.abs_diff(dpi);
        if distance < best_distance {
            best = known;
            best_distance = distance;
        }
    }
    best
}
