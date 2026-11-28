//! Wire-level codec for the A4Tech Bloody P91 vendor HID channel (`09DA:3110`).
//!
//! This crate is the only place that knows about bytes, offsets, checksums and
//! opcodes. Everything above it (device state, CLI, TUI, GUI) works with typed
//! values only.
//!
//! ```no_run
//! use p91_protocol::dpi;
//! use p91_protocol::page::{Page00, PageSet};
//! use p91_protocol::transaction::Transaction;
//!
//! let page = Page00::with_dpi_code(dpi::dpi_to_code(1600).unwrap());
//! let transaction = Transaction::apply(0x24, PageSet::new(page));
//! assert_eq!(transaction.write_count(), 14);
//! ```
//!
//! Layers: [`frame`] (bytes) → [`checksum`]/[`page`] (structs) →
//! [`transaction`] (plan) → [`transport`] (OS).
#![warn(missing_docs)]

pub mod checksum;
pub mod commands;
pub mod consts;
pub mod dpi;
pub mod frame;
pub mod hex;
#[cfg(feature = "hid")]
pub mod hid;
pub mod mock;
pub mod page;
pub mod transaction;
pub mod transport;

pub use checksum::Checksum;
pub use commands::CommandError;
pub use consts::{PACKET_LEN, PRODUCT_ID, REPORT_ID, VENDOR_ID, VENDOR_INTERFACE};
pub use dpi::DpiError;
pub use frame::{Frame, FrameError};
pub use hex::HexError;
pub use page::{Page00, PageError, PageSet};
pub use transaction::{Direction, Step, Transaction};
pub use transport::{Transport, TransportError};
