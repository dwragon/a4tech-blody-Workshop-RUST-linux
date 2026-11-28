//! All wire-level constants of the Bloody P91 vendor channel.
//!
//! Nothing in the rest of the workspace is allowed to contain magic numbers:
//! they all live here. Values are taken from `mouse reverse.md` and the Frida
//! captures in the repository root.
//!
//! Each constant is marked:
//! `✅` = confirmed by a capture, `⚠️` = hypothesis, `❓` = unknown.

/// HID report ID of every vendor packet (`✅` all captures start with `07`).
pub const REPORT_ID: u8 = 0x07;

/// Vendor packet length. Note: **64**, not 72 (`✅`).
pub const PACKET_LEN: usize = 64;

/// `idVendor` of the Bloody P91 (`✅` `740100000000da0910311200` from `IOCTL b01a8`).
pub const VENDOR_ID: u16 = 0x09da;
/// `idProduct` of the Bloody P91 (`✅`).
pub const PRODUCT_ID: u16 = 0x3110;
/// Vendor collection lives on USB interface 2 (`MI_02 & COL05`, `✅`).
///
/// The interface alone is **not** unique: on Windows `MI_02 & COL02`, `COL03`
/// and `COL05` all report interface 2, so the collection is identified by its
/// HID usage below and this value is only a fallback.
pub const VENDOR_INTERFACE: i32 = 2;
/// HID usage page of the vendor collection (`✅` `MI_02 & Col05` on Windows).
pub const VENDOR_USAGE_PAGE: u16 = 0xff32;
/// HID usage of the vendor collection (`✅` `MI_02 & Col05` on Windows).
pub const VENDOR_USAGE: u16 = 0x04c0;
/// `bcdDevice` of the reversed unit (`✅`).
pub const BCD_DEVICE: u16 = 0x0012;

/// Two-byte opcodes. `bytes[0]` is always [`REPORT_ID`], so an opcode is the
/// pair `(bytes[0], bytes[1])` read as a big-endian `u16`.
pub mod op {
    /// Device passport: poll rate, block addresses, Mouse ID (`✅`).
    pub const PASSPORT: u16 = 0x0705;
    /// Apply DPI immediately, without touching non-volatile memory (`✅`).
    pub const DPI_LIVE: u16 = 0x070d;
    /// Backlight brightness, level at [`super::backlight::LEVEL`] (`✅`).
    pub const BACKLIGHT: u16 = 0x0711;
    /// Backlight read is `0703 06 05` + `GET_FEATURE` (`✅`).
    pub const BACKLIGHT_READ: u16 = 0x0703;
    /// Select the active profile slot, `0x80 | index` (`✅`).
    pub const PROFILE: u16 = 0x070c;
    /// Block/page access: read magic, write page, commit (`✅`).
    pub const MEMORY: u16 = 0x072f;
    /// Open/close the write session (`✅`).
    pub const SESSION: u16 = 0x0720;
    /// Sensor calibration block, sent at the end of every Apply (`✅`).
    pub const CALIBRATE: u16 = 0x0713;
}

/// Sub-commands of [`op::MEMORY`]: `bytes[2]` is the sub-opcode.
pub mod mem {
    /// `072f 00 [addr]` — read the 4-byte block magic (`✅`).
    pub const SUB_READ: u8 = 0x00;
    /// `072f 01 [addr] … a4a4` — commit the written pages (`✅`).
    pub const SUB_COMMIT: u8 = 0x01;
    /// `072f 79 [addr] [page] 80 …` — write a page (`✅`).
    pub const SUB_WRITE_PAGE: u8 = 0x79;

    /// `0x80` flag shared by `0711`, `0713`, `072f`, `070c`: "write" (`✅`).
    pub const WRITE_FLAG: u8 = 0x80;

    /// Header of a block returned by [`SUB_READ`] (`a4a4 ffff <magic>`).
    pub const BLOCK_MAGIC: [u8; 4] = [0xa4, 0xa4, 0xff, 0xff];
    /// Placeholder written into `page00[8..12]` (`✅` reads back as `a4a4ffff`).
    pub const PAGE_PLACEHOLDER: [u8; 4] = [0xff, 0xff, 0xff, 0xff];
    /// Tail marker of the commit packet (`✅`).
    pub const COMMIT_MARKER: [u8; 2] = [0xa4, 0xa4];

    /// The sensitivity block is always written as these 8 pages, in this order.
    pub const PAGES: [u8; 8] = [0x00, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70];
    /// Page payload is `bytes[8..64]`.
    pub const PAYLOAD_OFFSET: usize = 8;
    /// `64 - 8`.
    pub const PAYLOAD_LEN: usize = super::PACKET_LEN - PAYLOAD_OFFSET;
    /// Number of pages written by one Apply transaction.
    pub const PAGE_COUNT: usize = PAGES.len();
}

/// Layout of `page00` of the sensitivity block (absolute frame offsets).
pub mod page00 {
    /// `8..12` placeholder.
    pub const PLACEHOLDER: usize = 8;
    /// `12..16` two LE `u16` checksums (A, B) — the "magic" of the block.
    pub const CHECKSUM: usize = 12;
    /// `16..18` constant `4` in every capture.
    pub const FLAGS: usize = 16;
    /// `18..20` DPI mode index (0-based), mirrors `070d[9]`.
    pub const MODE: usize = 18;
    /// `20..22` unknown word, mirrors `070d[10]` (`0x0040` usually).
    pub const AXIS_A: usize = 20;
    /// `22..24` unknown word, mirrors `070d[11]` (`0x0040` usually).
    pub const AXIS_B: usize = 22;
    /// `24..26` applied DPI code (see [`super::dpi`]).
    pub const DPI: usize = 24;
    /// `26..40` seven words that are constant in every capture.
    pub const TAIL: usize = 26;
    /// Number of words in [`TAIL`].
    pub const TAIL_WORDS: usize = 7;

    /// Value of [`FLAGS`] seen in every capture.
    pub const DEFAULT_FLAGS: u16 = 0x0004;
    /// Value of [`AXIS_A`]/[`AXIS_B`] in every steady-state capture.
    pub const DEFAULT_AXIS: u16 = 0x0040;
    /// Constant tail words (`4000 4000 1b00 4000 4000 2400 4000`).
    pub const DEFAULT_TAIL: [u16; TAIL_WORDS] =
        [0x0040, 0x0040, 0x001b, 0x0040, 0x0040, 0x0024, 0x0040];
}

/// Layout of the `070d` "apply DPI now" packet.
pub mod dpi_live {
    /// `04` in every capture.
    pub const FLAGS: usize = 8;
    /// Mode index, mirrors [`super::page00::MODE`].
    pub const MODE: usize = 9;
    /// Unknown word (`0x40` usually), mirrors [`super::page00::AXIS_A`].
    pub const AXIS_A: usize = 10;
    /// Unknown word (`0x40` usually), mirrors [`super::page00::AXIS_B`].
    pub const AXIS_B: usize = 11;
    /// DPI code, mirrors [`super::page00::DPI`].
    pub const DPI: usize = 12;
    /// `02` in every capture.
    pub const TRAILER: usize = 13;
    /// Constant value of [`FLAGS`].
    pub const DEFAULT_FLAGS: u8 = 0x04;
    /// Constant value of [`TRAILER`].
    pub const DEFAULT_TRAILER: u8 = 0x02;
}

/// Layout of the backlight packets.
pub mod backlight {
    /// `bytes[4] = 0x80` in `0711 …`.
    pub const WRITE_FLAG: usize = 4;
    /// Brightness level 0..=3.
    pub const LEVEL: usize = 8;
    /// `0703 06 05` = "read brightness", answer in `bytes[8]`.
    pub const READ_TAG: [u8; 2] = [0x06, 0x05];
    /// `0703 06 06` = "leave brightness widget" (sent right after a read).
    pub const READ_TAG_DONE: [u8; 2] = [0x06, 0x06];
    /// Highest valid brightness level.
    pub const MAX_LEVEL: u8 = 3;
}

/// Layout of the `070c` profile-select packet.
pub mod profile_select {
    /// `06` in every capture.
    pub const TAG: usize = 8;
    /// `0x80 | index` (0-based index).
    pub const ID: usize = 9;
    /// `01` in every capture.
    pub const TRAILER: usize = 10;
    /// Constant value of [`TAG`].
    pub const DEFAULT_TAG: u8 = 0x06;
    /// Constant value of [`TRAILER`].
    pub const DEFAULT_TRAILER: u8 = 0x01;
    /// Bit that turns a profile index into a "select" command.
    pub const SELECT_BIT: u8 = 0x80;
}

/// Layout of the `0720` write-session packets.
pub mod session {
    /// `bytes[7] = 01` opens, `00` closes the transaction.
    ///
    /// Note: unlike the other commands the flag sits at offset 7, not 8 —
    /// verified against `0720 00000000 0000 01 00` in every capture.
    pub const STATE: usize = 7;
}

/// Layout of the `0713` calibration packet.
pub mod calibrate {
    /// `bytes[4] = 0x80`.
    pub const FLAG: usize = 4;
    /// `bytes[8] = 0x80`.
    pub const TAIL: usize = 8;
    /// Value written to both [`FLAG`] and [`TAIL`].
    pub const VALUE: u8 = 0x80;
}

/// Offsets inside the `0705` passport answer.
pub mod passport {
    /// `10..12` poll rate in Hz, LE `u16` (`e8 03` = 1000).
    pub const POLL_RATE: usize = 10;
    /// `13` address of the sensitivity block (`0x24` on P91).
    pub const SENS_BLOCK: usize = 13;
    /// `15` address of the second (profile level) block (`0x26`).
    pub const PROFILE_BLOCK: usize = 15;
    /// `28..32` Mouse ID in on-wire order; reversed for display.
    pub const MOUSE_ID: usize = 28;
    /// Length of the Mouse ID in bytes.
    pub const MOUSE_ID_LEN: usize = 4;
}
