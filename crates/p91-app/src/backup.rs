//! Backups: what the tool read from the mouse before touching anything.
//!
//! A backup always carries the resendable state. The page dump is optional: the
//! device does not support reading pages back (see `docs/protocol.md`), so a
//! backup is restored by re-sending the state, and a `pages` block is only
//! honoured when one was imported from somewhere else.

use std::path::Path;

use p91_device::MouseState;
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::time;

/// Version of the on-disk format.
pub const SCHEMA: u32 = 1;

/// One dumped page, hex-encoded.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PageDump {
    /// Page number (`0x00`, `0x10`, …).
    pub page: u8,
    /// 56-byte payload as hex.
    pub data: String,
}

/// Everything needed to put the mouse back.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Backup {
    /// Format version.
    pub schema: u32,
    /// ISO-8601 UTC timestamp.
    pub created: String,
    /// Raw epoch seconds.
    pub unix_seconds: u64,
    /// Mouse ID the dump was taken from.
    pub mouse_id: String,
    /// Poll rate reported by the passport.
    pub poll_rate_hz: u16,
    /// Sensitivity block address.
    pub sensitivity_block: u8,
    /// Second block address.
    pub profile_block: u8,
    /// Brightness at the moment of the dump.
    pub brightness: u8,
    /// Magic of the sensitivity block.
    pub magic_sensitivity: String,
    /// Magic of the second block.
    pub magic_profile: String,
    /// The state that can be re-sent even without a page dump.
    pub state: MouseState,
    /// Full page dump, when one was collected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<Vec<PageDump>>,
}

impl Backup {
    /// Suggested file name, sortable and unique.
    pub fn file_name(&self) -> String {
        format!(
            "p91-{}-{}.json",
            self.mouse_id,
            time::file_stamp(self.unix_seconds)
        )
    }

    /// Stamp the backup with the current time.
    pub fn with_now(mut self) -> Self {
        let seconds = time::unix_seconds();
        self.unix_seconds = seconds;
        self.created = time::iso_timestamp(seconds);
        self
    }

    /// Serialize to JSON.
    pub fn to_json(&self) -> Result<String, AppError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Parse JSON.
    pub fn from_json(text: &str) -> Result<Self, AppError> {
        Ok(serde_json::from_str(text)?)
    }

    /// Read a backup file.
    ///
    /// The path is part of the message on purpose: a bare `os error 2` tells
    /// nobody that `restore` looked in the current directory for a file that
    /// lives in `~/.config/p91mouse/backups`.
    pub fn load(path: &Path) -> Result<Self, AppError> {
        let text = std::fs::read_to_string(path).map_err(|error| {
            AppError::other(format!(
                "cannot read the backup {}: {error}",
                path.display()
            ))
        })?;
        Self::from_json(&text).map_err(|error| {
            AppError::other(format!(
                "{} is not a p91mouse backup: {error}",
                path.display()
            ))
        })
    }

    /// Write a backup file, creating the directory.
    pub fn save(&self, path: &Path) -> Result<(), AppError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.to_json()?)?;
        Ok(())
    }
}
