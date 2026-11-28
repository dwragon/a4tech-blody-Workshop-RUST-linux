//! The atomic Apply transaction — a pure description of what will be sent.
//!
//! Built entirely in memory, so it is exactly what `--dry-run` prints and what
//! the integration tests compare against the captures.

use crate::commands;
use crate::consts::mem;
use crate::frame::Frame;
use crate::page::{Page00, PageSet};

/// Direction of one exchange.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    /// `HidD_SetFeature` / `HIDIOCSFEATURE`.
    Set,
    /// `HidD_SetFeature` followed by `HidD_GetFeature` into the same buffer.
    Get,
}

/// One step of a transaction.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Step {
    /// Whether the step reads an answer.
    pub direction: Direction,
    /// The packet.
    pub frame: Frame,
}

impl Step {
    /// A `SET_FEATURE` step.
    pub fn set(frame: Frame) -> Self {
        Self {
            direction: Direction::Set,
            frame,
        }
    }

    /// A `SET + GET` step (the request is sent with the same buffer).
    pub fn get(frame: Frame) -> Self {
        Self {
            direction: Direction::Get,
            frame,
        }
    }
}

/// A whole Apply transaction, in wire order.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Transaction {
    /// Address of the block being written (from the passport).
    pub block_addr: u8,
    /// The pages that will be written.
    pub pages: PageSet,
    /// Packets, in order.
    pub steps: Vec<Step>,
}

impl Transaction {
    /// `070d` only — "Apply now", nothing reaches non-volatile memory.
    pub fn live(page00: &Page00) -> Step {
        Step::set(live_dpi_frame(page00))
    }

    /// The full transaction: live DPI, read magic, open session, 8 pages,
    /// commit, calibration, close session.
    pub fn apply(block_addr: u8, pages: PageSet) -> Self {
        let mut steps = Vec::with_capacity(2 + mem::PAGE_COUNT + 4);
        steps.push(Self::live(&pages.page00));

        let read = commands::memory_read(block_addr);
        steps.push(Step::set(read));
        steps.push(Step::get(read));

        let open = commands::session_marker(true);
        steps.push(Step::set(open));
        steps.push(Step::get(open));

        for (page, payload) in pages.pages() {
            steps.push(Step::set(commands::memory_write_page(
                block_addr, page, &payload,
            )));
        }

        steps.push(Step::set(commands::memory_commit(block_addr)));
        steps.push(Step::set(commands::calibrate_request()));

        let close = commands::session_marker(false);
        steps.push(Step::set(close));
        steps.push(Step::get(close));

        Self {
            block_addr,
            pages,
            steps,
        }
    }

    /// Replay a raw set of pages (restore from a byte-for-byte backup).
    pub fn write_pages(
        block_addr: u8,
        pages: [(u8, [u8; mem::PAYLOAD_LEN]); mem::PAGE_COUNT],
    ) -> Self {
        let mut steps = Vec::with_capacity(mem::PAGE_COUNT + 5);
        let open = commands::session_marker(true);
        steps.push(Step::set(open));
        steps.push(Step::get(open));
        for (page, payload) in pages {
            steps.push(Step::set(commands::memory_write_page(
                block_addr, page, &payload,
            )));
        }
        steps.push(Step::set(commands::memory_commit(block_addr)));
        steps.push(Step::set(commands::calibrate_request()));
        let close = commands::session_marker(false);
        steps.push(Step::set(close));
        steps.push(Step::get(close));
        Self {
            block_addr,
            pages: PageSet::default(),
            steps,
        }
    }

    /// Magic the block must report once the commit succeeded.
    pub fn expected_magic(&self) -> [u8; 4] {
        self.pages.magic()
    }

    /// Number of `SET_FEATURE` packets.
    pub fn write_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|step| step.direction == Direction::Set)
            .count()
    }

    /// Number of `GET_FEATURE` packets.
    pub fn read_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|step| step.direction == Direction::Get)
            .count()
    }
}

/// `070d` packet for a typed page.
pub fn live_dpi_frame(page00: &Page00) -> Frame {
    commands::dpi_live_request(
        page00.mode as u8,
        page00.axis_a as u8,
        page00.axis_b as u8,
        page00.dpi_code,
    )
}
