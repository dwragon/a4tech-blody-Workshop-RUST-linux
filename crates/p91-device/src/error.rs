//! Errors of the device layer.

use p91_protocol::{Frame, FrameError, TransportError};

/// Anything that can go wrong while talking to the mouse.
#[derive(Debug, thiserror::Error)]
pub enum DeviceError {
    /// The HID channel failed.
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// A frame could not be decoded.
    #[error(transparent)]
    Protocol(#[from] FrameError),
    /// The answer does not look like what the command promised.
    #[error("{command} answered unexpectedly: {frame}")]
    UnexpectedAnswer {
        /// Human-readable command name.
        command: String,
        /// Raw answer.
        frame: String,
    },
    /// The mouse has never been initialised by Bloody WorkShop.
    #[error(
        "the mouse looks uninitialised (empty passport); refusing write operations without --force"
    )]
    NotInitialized,
    /// Read-back did not match what was written.
    #[error("verification failed: expected magic {expected}, device reports {got}")]
    VerifyFailed {
        /// Magic that should have been stored.
        expected: String,
        /// Magic read back from the device.
        got: String,
    },
    /// A value the protocol cannot express.
    #[error("unsupported value: {0}")]
    Unsupported(String),
}

impl DeviceError {
    /// Build [`DeviceError::UnexpectedAnswer`].
    pub fn unexpected(command: impl Into<String>, frame: &Frame) -> Self {
        Self::UnexpectedAnswer {
            command: command.into(),
            frame: frame.to_hex(),
        }
    }
}
