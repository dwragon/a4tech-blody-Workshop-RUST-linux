//! Golden-dump tests: every assertion below is a fact taken from the Frida
//! captures, so a regression in the codec breaks the build.

use p91_protocol::checksum::{self, Checksum};
use p91_protocol::dpi;
use p91_protocol::frame::Frame;
use p91_protocol::page::{self, Page00, PageSet};
use p91_protocol::transaction::{Direction, Transaction};

fn fixture(name: &str) -> Vec<Frame> {
    let text = match name {
        "apply_400" => include_str!("fixtures/apply_400.txt"),
        "sweep_page00" => include_str!("fixtures/sweep_page00.txt"),
        other => panic!("unknown fixture {other}"),
    };
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            Frame::from_hex(line).unwrap_or_else(|error| panic!("bad fixture line {line}: {error}"))
        })
        .collect()
}

#[test]
fn apply_transaction_is_byte_identical_to_the_capture() {
    let golden = fixture("apply_400");
    assert_eq!(golden.len(), 14, "14 SET_FEATURE packets in the capture");

    let transaction = Transaction::apply(0x24, PageSet::new(Page00::with_dpi_code(0x08)));
    assert_eq!(transaction.write_count(), 14);
    assert_eq!(transaction.read_count(), 3);

    let writes: Vec<Frame> = transaction
        .steps
        .iter()
        .filter(|step| step.direction == Direction::Set)
        .map(|step| step.frame)
        .collect();
    assert_eq!(writes, golden);

    // Every GET reuses the frame of the preceding SET, exactly like the log.
    for pair in transaction.steps.windows(2) {
        if pair[1].direction == Direction::Get {
            assert_eq!(pair[0].frame, pair[1].frame);
        }
    }

    assert_eq!(transaction.expected_magic(), [0xc1, 0x95, 0x71, 0x1f]);
}

#[test]
fn sweep_checksums_recompute_to_the_captured_magic() {
    let sweep = fixture("sweep_page00");
    assert_eq!(sweep.len(), 16);
    for frame in &sweep {
        let payload = frame.payload_array();
        assert_eq!(
            page::stored_checksum(&payload),
            checksum::compute(&payload),
            "checksum mismatch for {}",
            frame.to_hex()
        );
        // Decoding must survive: the layout assumptions hold everywhere.
        Page00::decode(&payload).expect("page00 must decode");
    }
}

#[test]
fn sweep_reproduces_itself() {
    // Encoding the decoded page back must return the captured bytes.
    for frame in fixture("sweep_page00") {
        let payload = frame.payload_array();
        let decoded = Page00::decode(&payload).expect("page00 must decode");
        assert_eq!(
            decoded.encode(),
            payload,
            "re-encode differs for {}",
            frame.to_hex()
        );
    }
}

#[test]
fn decoded_sweep_codes_match_the_captured_dpi_values() {
    let codes = [
        0x01u8, 0x04, 0x06, 0x08, 0x0b, 0x12, 0x16, 0x24, 0x2e, 0x37, 0x40, 0x49, 0x5c, 0x73, 0x73,
        0x73,
    ];
    let dpis = [
        100u16, 200, 300, 400, 500, 800, 1000, 1600, 2000, 2400, 2800, 3200, 4000, 5000, 5000, 5000,
    ];
    for (frame, (code, dpi)) in fixture("sweep_page00")
        .iter()
        .zip(codes.iter().zip(dpis.iter()))
    {
        let decoded = Page00::decode(&frame.payload_array()).expect("page00 must decode");
        assert_eq!(decoded.dpi_code, *code, "wire code in {}", frame.to_hex());
        assert_eq!(dpi::code_to_dpi(*code), Ok(*dpi));
        assert_eq!(dpi::dpi_to_code(*dpi), Ok(*code));
    }
}

#[test]
fn unknown_axis_words_are_preserved_verbatim() {
    // The last two sweep transactions carry `4d4d` and `6666` in page00[20..24].
    let sweep = fixture("sweep_page00");
    let first = Page00::decode(&sweep[14].payload_array()).expect("decode");
    assert_eq!((first.axis_a, first.axis_b), (0x004d, 0x004d));
    let second = Page00::decode(&sweep[15].payload_array()).expect("decode");
    assert_eq!((second.axis_a, second.axis_b), (0x0066, 0x0066));
}

#[test]
fn dpi_table_is_self_consistent() {
    for &(dpi, code) in dpi::CONFIRMED {
        assert_eq!(dpi::dpi_to_code(dpi), Ok(code), "dpi {dpi}");
        assert_eq!(dpi::code_to_dpi(code), Ok(dpi), "code {code:#04x}");
        assert!(dpi::is_confirmed(dpi));
    }
    // Every multiple of 100 in range has a code, and the mapping is injective.
    let mut seen = Vec::new();
    let mut value = dpi::MIN_DPI;
    while value <= dpi::MAX_DPI {
        let code = dpi::dpi_to_code(value).expect("every step has a code");
        assert!(!seen.contains(&code), "code {code:#04x} is ambiguous");
        seen.push(code);
        value += dpi::DPI_STEP;
    }
    assert_eq!(dpi::dpi_to_code(150), Err(dpi::DpiError::NotStepped(150)));
    assert!(matches!(
        dpi::dpi_to_code(50),
        Err(dpi::DpiError::OutOfRange(50))
    ));
}

#[test]
fn incremental_checksum_matches_full_recompute() {
    let old = Page00::with_dpi_code(0x08).encode();
    let mut new_page = Page00::with_dpi_code(0x49);
    new_page.mode = 3;
    new_page.axis_a = 0x004d;
    let new = new_page.encode();

    let prev = page::stored_checksum(&old);
    let updated = checksum::update(prev, &old, &new);
    assert_eq!(updated, checksum::compute(&new));
}

#[test]
fn checksum_matches_every_captured_row() {
    // `mouse reverse.md` §5: the A/B pairs verified by hand.
    let rows = [
        (0x01u8, "ba95391f"),
        (0x04, "bd95511f"),
        (0x08, "c195711f"),
        (0x24, "dd955120"),
        (0x49, "02967921"),
        (0x5c, "15961122"),
    ];
    for (code, magic) in rows {
        let page = Page00::with_dpi_code(code);
        assert_eq!(page.checksum().to_hex(), magic, "dpi code {code:#04x}");
        assert_eq!(Checksum::from_hex(magic).expect("hex"), page.checksum());
    }
}

#[test]
fn frame_rejects_wrong_input() {
    assert!(Frame::from_hex("0705").is_err());
    let mut other = Frame::command(0x0705);
    other.set_byte(0, 0x08);
    assert!(Frame::from_slice(other.as_bytes()).is_err());
    let frame = Frame::command(0x0705);
    assert_eq!(frame.opcode(), 0x0705);
    assert_eq!(Frame::from_hex(&frame.to_hex()).expect("roundtrip"), frame);
}
