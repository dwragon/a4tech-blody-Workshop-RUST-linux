//! Typed state of the mouse — what the user edits and what gets applied.

use p91_protocol::consts::{backlight, page00};
use p91_protocol::dpi;
use p91_protocol::page::Page00;
use serde::{Deserialize, Serialize};

use crate::error::DeviceError;

/// Number of profile slots the P91 exposes (1 and 2 on the wire).
pub const PROFILE_SLOTS: u8 = 2;
/// Lowest profile index (0-based).
pub const FIRST_PROFILE: u8 = 0;
/// Highest profile index (0-based).
pub const LAST_PROFILE: u8 = PROFILE_SLOTS - 1;

fn default_axis() -> u16 {
    page00::DEFAULT_AXIS
}

/// Sensitivity page of one profile.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Sensitivity {
    /// DPI of the currently selected mode, `100..=8000` with step 100.
    pub dpi: u16,
    /// Mode (DPI step) index, 0-based.
    #[serde(default)]
    pub mode: u8,
    /// Unknown field mirrored into `page00[20..22]` — preserved, not invented.
    #[serde(default = "default_axis")]
    pub axis_a: u16,
    /// Unknown field mirrored into `page00[22..24]`.
    #[serde(default = "default_axis")]
    pub axis_b: u16,
}

impl Default for Sensitivity {
    fn default() -> Self {
        Self {
            dpi: 800, // the value the reversed unit was sitting on
            mode: 0,
            axis_a: page00::DEFAULT_AXIS,
            axis_b: page00::DEFAULT_AXIS,
        }
    }
}

impl Sensitivity {
    /// Validate against the protocol limits before anything is sent.
    pub fn validate(&self) -> Result<(), DeviceError> {
        dpi::dpi_to_code(self.dpi).map_err(|error| DeviceError::Unsupported(error.to_string()))?;
        Ok(())
    }

    /// Builder shorthand.
    pub fn with_dpi(dpi: u16) -> Self {
        Self {
            dpi,
            ..Self::default()
        }
    }

    /// Typed state → `page00` (checksum included).
    pub fn to_page00(&self) -> Result<Page00, DeviceError> {
        self.validate()?;
        let code = dpi::dpi_to_code(self.dpi)
            .map_err(|error| DeviceError::Unsupported(error.to_string()))?;
        Ok(Page00 {
            flags: page00::DEFAULT_FLAGS,
            mode: self.mode as u16,
            axis_a: self.axis_a,
            axis_b: self.axis_b,
            dpi_code: code,
            tail: page00::DEFAULT_TAIL,
        })
    }

    /// `page00` → typed state.
    pub fn from_page00(page: &Page00) -> Result<Self, DeviceError> {
        let dpi = dpi::code_to_dpi(page.dpi_code)
            .map_err(|error| DeviceError::Unsupported(error.to_string()))?;
        Ok(Self {
            dpi,
            mode: page.mode.min(u8::MAX as u16) as u8,
            axis_a: page.axis_a,
            axis_b: page.axis_b,
        })
    }
}

/// Everything the tool can read back or set.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct MouseState {
    /// Sensitivity page.
    pub sensitivity: Sensitivity,
    /// Backlight brightness, `0..=3`.
    ///
    /// `None` means "the backlight was never edited": `apply` then leaves the
    /// device value alone instead of sending the `0` default. Writing that
    /// default is exactly what switched the backlight off on a fresh Linux
    /// install (the draft had no file yet, the device was sitting on `2`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u8>,
    /// Active profile index, 0-based.
    pub active_profile: u8,
}

impl MouseState {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), DeviceError> {
        self.sensitivity.validate()?;
        if let Some(level) = self.brightness {
            if level > backlight::MAX_LEVEL {
                return Err(DeviceError::Unsupported(format!(
                    "brightness {level} is outside 0..={}",
                    backlight::MAX_LEVEL
                )));
            }
        }
        if self.active_profile > LAST_PROFILE {
            return Err(DeviceError::Unsupported(format!(
                "profile {} is outside {FIRST_PROFILE}..={LAST_PROFILE}",
                self.active_profile
            )));
        }
        Ok(())
    }

    /// True when the sensitivity part would produce the same bytes.
    pub fn same_sensitivity(&self, other: &Self) -> bool {
        match (self.sensitivity.to_page00(), other.sensitivity.to_page00()) {
            (Ok(left), Ok(right)) => left == right,
            _ => false,
        }
    }
}
