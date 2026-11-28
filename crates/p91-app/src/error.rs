//! Errors of the application layer.

/// Anything the use cases can fail with.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// Device-level failure.
    #[error(transparent)]
    Device(#[from] p91_device::DeviceError),
    /// Filesystem failure.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// Broken TOML input.
    #[error("toml: {0}")]
    TomlDecode(#[from] toml::de::Error),
    /// TOML that cannot be written.
    #[error("toml: {0}")]
    TomlEncode(#[from] toml::ser::Error),
    /// Broken JSON input.
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    /// Everything else, with a message meant for the user.
    #[error("{0}")]
    Other(String),
}

impl AppError {
    /// Shortcut for [`AppError::Other`].
    pub fn other(message: impl Into<String>) -> Self {
        Self::Other(message.into())
    }
}
