//! The transport abstraction — the only place where frames meet an OS.

use crate::frame::Frame;

/// Transport failure.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TransportError {
    /// Everything that is not a codec problem: open/IO/timeout.
    #[error("{0}")]
    Message(String),
}

impl TransportError {
    /// Shortcut for [`TransportError::Message`].
    pub fn new(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}

/// Direction of a recorded exchange.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    /// `SET_FEATURE`.
    Set,
    /// `SET_FEATURE` + `GET_FEATURE`.
    Get,
}

/// One exchange kept for the debug log.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Exchange {
    /// What was requested.
    pub direction: Direction,
    /// The request packet.
    pub request: Frame,
    /// The answer, when the device replied.
    pub reply: Option<Frame>,
    /// Error text, when the exchange failed.
    pub error: Option<String>,
}

/// A bidirectional vendor channel.
///
/// The protocol layer only ever talks to this trait, so the whole device can be
/// mocked in tests and the codec can be exercised without hardware.
pub trait Transport {
    /// Write one 64-byte feature report.
    fn set_feature(&mut self, frame: &Frame) -> Result<(), TransportError>;

    /// Write a request and read the answer into the same buffer
    /// (`HidD_GetFeature` semantics).
    fn get_feature(&mut self, frame: &Frame) -> Result<Frame, TransportError>;

    /// Human-readable description for logs and `--json` output.
    fn describe(&self) -> String {
        String::from("transport")
    }
}

/// Decorator that records every exchange, for `-v` / `p91mouse raw`.
pub struct Recorder<T: Transport> {
    inner: T,
    log: Vec<Exchange>,
}

impl<T: Transport> Recorder<T> {
    /// Wrap a transport.
    pub fn new(inner: T) -> Self {
        Self {
            inner,
            log: Vec::new(),
        }
    }

    /// Recorded exchanges, oldest first.
    pub fn exchanges(&self) -> &[Exchange] {
        &self.log
    }

    /// Drop the wrapper and take the log.
    pub fn into_parts(self) -> (T, Vec<Exchange>) {
        (self.inner, self.log)
    }
}

impl<T: Transport> Transport for Recorder<T> {
    fn set_feature(&mut self, frame: &Frame) -> Result<(), TransportError> {
        let result = self.inner.set_feature(frame);
        self.log.push(Exchange {
            direction: Direction::Set,
            request: *frame,
            reply: None,
            error: result.as_ref().err().map(|error| error.to_string()),
        });
        result
    }

    fn get_feature(&mut self, frame: &Frame) -> Result<Frame, TransportError> {
        let result = self.inner.get_feature(frame);
        self.log.push(Exchange {
            direction: Direction::Get,
            request: *frame,
            reply: result.as_ref().ok().copied(),
            error: result.as_ref().err().map(|error| error.to_string()),
        });
        result
    }

    fn describe(&self) -> String {
        self.inner.describe()
    }
}
