//! Named presets (`profiles/*.toml`) and the pending draft (`draft.toml`).
//!
//! The draft is the literal implementation of the WorkShop UX rule: the CLI
//! edits files, nothing reaches the mouse until `apply`.

use std::path::Path;

use p91_device::{MouseState, Sensitivity};
use serde::{Deserialize, Serialize};

use crate::error::AppError;

/// Version of the on-disk format.
pub const SCHEMA: u32 = 1;

fn default_schema() -> u32 {
    SCHEMA
}

/// A named set of settings, diffable and portable.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Profile {
    /// Format version.
    #[serde(default = "default_schema")]
    pub schema: u32,
    /// Human-readable name (also the file name).
    pub name: String,
    /// Mouse ID the profile was captured from, informational only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouse_id: Option<String>,
    /// Sensitivity page.
    pub sensitivity: Sensitivity,
    /// Backlight brightness, `None` when the preset does not pin it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u8>,
    /// Profile slot the preset belongs to.
    #[serde(default)]
    pub profile: u8,
}

impl Profile {
    /// Capture the current state under a name.
    pub fn from_state(name: impl Into<String>, state: &MouseState) -> Self {
        Self {
            schema: SCHEMA,
            name: name.into(),
            mouse_id: None,
            sensitivity: state.sensitivity,
            brightness: state.brightness,
            profile: state.active_profile,
        }
    }

    /// Turn the preset back into a state the device layer accepts.
    pub fn to_state(&self) -> MouseState {
        MouseState {
            sensitivity: self.sensitivity,
            brightness: self.brightness,
            active_profile: self.profile,
        }
    }

    /// Serialize as TOML (stable field order, trailing newline).
    pub fn to_toml(&self) -> Result<String, AppError> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Parse TOML.
    pub fn from_toml(text: &str) -> Result<Self, AppError> {
        Ok(toml::from_str(text)?)
    }

    /// Read a preset file.
    pub fn load(path: &Path) -> Result<Self, AppError> {
        Self::from_toml(&std::fs::read_to_string(path)?)
    }

    /// Write a preset file, creating the directory.
    pub fn save(&self, path: &Path) -> Result<(), AppError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.to_toml()?)?;
        Ok(())
    }
}

/// Settings the user edited but did not send to the mouse yet.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Draft {
    /// Format version.
    #[serde(default = "default_schema")]
    pub schema: u32,
    /// Mouse ID the draft was created for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// The pending state.
    pub state: MouseState,
    /// Set as soon as anything is edited, cleared on a successful apply.
    #[serde(default)]
    pub dirty: bool,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            device: None,
            state: MouseState::default(),
            dirty: false,
        }
    }
}

impl Draft {
    /// Load a draft, or `None` when the file does not exist yet.
    pub fn load(path: &Path) -> Result<Option<Self>, AppError> {
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(toml::from_str(&std::fs::read_to_string(path)?)?))
    }

    /// Load a draft, falling back to defaults.
    pub fn load_or_default(path: &Path) -> Result<Self, AppError> {
        Ok(Self::load(path)?.unwrap_or_default())
    }

    /// Write the draft (creating the directory).
    pub fn save(&self, path: &Path) -> Result<(), AppError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, toml::to_string_pretty(self)?)?;
        Ok(())
    }
}
