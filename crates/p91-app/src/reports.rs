//! Machine-readable reports — the `--json` output of every subcommand.

use p91_device::{ApplyOutcome, MouseState};
use p91_protocol::page::PageSet;
use p91_protocol::transaction::{Direction, Transaction};
use serde::Serialize;

use crate::profile::Draft;

/// Device card (`p91mouse info`).
#[derive(Clone, Debug, Serialize)]
pub struct InfoReport {
    /// Model name.
    pub model: String,
    /// USB vendor ID, hex.
    pub vendor_id: String,
    /// USB product ID, hex.
    pub product_id: String,
    /// Mouse ID printed by Bloody WorkShop.
    pub mouse_id: String,
    /// Raw `bcdDevice` from sysfs (`0x0012`), when available.
    ///
    /// It is a binary-coded-decimal field, so it is shown verbatim instead of
    /// being formatted into a version string nobody can verify.
    pub firmware: Option<String>,
    /// Poll rate reported by the passport.
    pub poll_rate_hz: u16,
    /// Sensitivity block address (never hard-coded: `0x24` on the P91).
    pub sensitivity_block: u8,
    /// Second block address.
    pub profile_block: u8,
    /// False when the passport looks empty.
    pub initialized: bool,
    /// Backlight brightness, when it could be read.
    pub brightness: Option<u8>,
    /// Magic of the sensitivity block.
    pub magic_sensitivity: Option<String>,
    /// Magic of the second block.
    pub magic_profile: Option<String>,
    /// Local draft — the only source of the "current DPI", because the mouse
    /// does not report it back.
    pub draft: Option<DraftSummary>,
}

/// Subset of the draft shown in `info`.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DraftSummary {
    /// DPI stored in the draft.
    pub dpi: u16,
    /// Mode index stored in the draft.
    pub mode: u8,
    /// Profile index stored in the draft.
    pub active_profile: u8,
    /// Are there unapplied edits?
    pub dirty: bool,
}

impl DraftSummary {
    /// Project a draft.
    pub fn from_draft(draft: &Draft) -> Self {
        Self {
            dpi: draft.state.sensitivity.dpi,
            mode: draft.state.sensitivity.mode,
            active_profile: draft.state.active_profile,
            dirty: draft.dirty,
        }
    }
}

/// One packet of a planned transaction.
#[derive(Clone, Debug, Serialize)]
pub struct StepReport {
    /// `set` or `get`.
    pub direction: &'static str,
    /// The 64 bytes, hex.
    pub bytes: String,
}

/// One page of a planned transaction.
#[derive(Clone, Debug, Serialize)]
pub struct PageReport {
    /// Page number.
    pub page: u8,
    /// 56-byte payload, hex.
    pub payload: String,
}

/// `apply --dry-run` output.
#[derive(Clone, Debug, Serialize)]
pub struct TransactionReport {
    /// Block being written.
    pub block: u8,
    /// Magic the device must report afterwards.
    pub expected_magic: String,
    /// Number of `SET_FEATURE` packets.
    pub writes: usize,
    /// Number of `GET_FEATURE` packets.
    pub reads: usize,
    /// Packets, in wire order.
    pub steps: Vec<StepReport>,
    /// Pages that will be written.
    pub pages: Vec<PageReport>,
}

impl TransactionReport {
    /// Flatten a transaction.
    pub fn from_transaction(transaction: &Transaction) -> Self {
        let steps = transaction
            .steps
            .iter()
            .map(|step| StepReport {
                direction: match step.direction {
                    Direction::Set => "set",
                    Direction::Get => "get",
                },
                bytes: step.frame.to_hex(),
            })
            .collect();
        let pages = transaction
            .pages
            .pages()
            .iter()
            .map(|(page, payload)| PageReport {
                page: *page,
                payload: p91_protocol::hex::to_hex(payload),
            })
            .collect();
        Self {
            block: transaction.block_addr,
            expected_magic: p91_protocol::hex::to_hex(&transaction.expected_magic()),
            writes: transaction.write_count(),
            reads: transaction.read_count(),
            steps,
            pages,
        }
    }

    /// Plan for a state, without touching a device.
    pub fn dry_run(state: &MouseState, block: u8) -> Result<Self, crate::AppError> {
        let pages = PageSet::new(state.sensitivity.to_page00()?);
        Ok(Self::from_transaction(&Transaction::apply(block, pages)))
    }
}

/// Result of an Apply.
#[derive(Clone, Debug, Serialize)]
pub struct ApplyReport {
    /// `applied`, `already-applied` or `live-only`.
    pub outcome: &'static str,
    /// Magic after the operation.
    pub magic: Option<String>,
    /// Was the value read back?
    pub verified: bool,
    /// DPI that was requested.
    pub dpi: u16,
    /// Profile index that was requested.
    pub profile: u8,
    /// Backlight level written after the transaction; `None` when the state
    /// does not pin one and the device keeps its level.
    pub brightness: Option<u8>,
}

impl ApplyReport {
    /// Build from a state and the device answer.
    pub fn new(state: &MouseState, outcome: &ApplyOutcome) -> Self {
        let name = match outcome {
            ApplyOutcome::Applied { .. } => "applied",
            ApplyOutcome::AlreadyApplied { .. } => "already-applied",
            ApplyOutcome::LiveOnly => "live-only",
        };
        let verified = matches!(outcome, ApplyOutcome::Applied { verified: true, .. });
        Self {
            outcome: name,
            magic: outcome.magic_hex(),
            verified,
            dpi: state.sensitivity.dpi,
            profile: state.active_profile,
            brightness: state.brightness,
        }
    }
}

/// One HID collection (`p91mouse list`).
#[derive(Clone, Debug, Serialize)]
pub struct DeviceReport {
    /// OS path.
    pub path: String,
    /// USB interface number.
    pub interface: i32,
    /// HID usage page.
    pub usage_page: u16,
    /// HID usage.
    pub usage: u16,
    /// Is this the vendor collection?
    pub vendor: bool,
}
