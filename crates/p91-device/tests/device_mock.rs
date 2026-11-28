//! Integration tests against the in-memory device: identity, apply, verify,
//! idempotency, dry-run and fault injection.

use p91_device::{ApplyOptions, ApplyOutcome, DeviceError, Mouse, MouseState, Sensitivity};
use p91_protocol::mock::MockTransport;
use p91_protocol::page::PageSet;
use p91_protocol::transaction::Transaction;

fn attached() -> Mouse<MockTransport> {
    Mouse::attach(MockTransport::new()).expect("mock attaches")
}

#[test]
fn passport_is_parsed_like_the_reference_unit() {
    let mouse = attached();
    let passport = mouse.passport();
    assert_eq!(passport.poll_rate_hz, 1000);
    assert_eq!(passport.sensitivity_block, 0x24);
    assert_eq!(passport.profile_block, 0x26);
    assert_eq!(passport.mouse_id_hex(), "B97B588E");
    assert!(!passport.is_blank());
    assert!(passport.has_valid_blocks());
}

#[test]
fn attach_sends_the_passport_request_before_reading_the_answer() {
    // The real mouse answers a bare `0705` GET with zeros (verified on
    // hardware): the request must be written first, exactly like the vendor
    // tool does (`Q` then `GET_FEATURE`).
    let mouse = attached();
    let log = &mouse.transport().log;
    assert_eq!(log.len(), 2, "SET + GET");
    assert_eq!(log[0].direction, p91_protocol::transport::Direction::Set);
    assert_eq!(log[0].request.opcode(), 0x0705);
    assert_eq!(log[1].direction, p91_protocol::transport::Direction::Get);
    assert_eq!(log[1].request.opcode(), 0x0705);
}

#[test]
fn apply_writes_the_captured_transaction_and_verifies() {
    let mut mouse = attached();
    let state = MouseState {
        sensitivity: Sensitivity::with_dpi(400),
        ..MouseState::default()
    };

    let outcome = mouse
        .apply(&state, &ApplyOptions::default())
        .expect("apply");
    assert_eq!(
        outcome,
        ApplyOutcome::Applied {
            magic: [0xc1, 0x95, 0x71, 0x1f],
            verified: true,
        }
    );

    let mock = mouse.transport();
    assert_eq!(mock.sensitivity_magic(), [0xc1, 0x95, 0x71, 0x1f]);
    let page = mock.stored_page00().expect("page00 written");
    assert_eq!(
        page,
        Sensitivity::with_dpi(400).to_page00().unwrap().encode()
    );

    // 2 for the passport probe (SET + GET), 2 for the skip-if-equal read,
    // 17 for the transaction (14 SET + 3 GET) and 2 for the verifying read.
    assert_eq!(mock.writes, 23);
}

#[test]
fn applying_the_same_state_twice_is_idempotent() {
    let mut mouse = attached();
    let state = MouseState {
        sensitivity: Sensitivity::with_dpi(1600),
        ..MouseState::default()
    };

    mouse
        .apply(&state, &ApplyOptions::default())
        .expect("apply");
    let after_first = mouse.transport().writes;

    let outcome = mouse
        .apply(&state, &ApplyOptions::default())
        .expect("apply again");
    assert!(matches!(outcome, ApplyOutcome::AlreadyApplied { .. }));
    assert_eq!(
        mouse.transport().writes,
        after_first + 2,
        "only the magic probe may be sent"
    );
}

#[test]
fn live_only_apply_sends_exactly_one_packet() {
    let mut mouse = attached();
    let state = MouseState {
        sensitivity: Sensitivity::with_dpi(2000),
        ..MouseState::default()
    };

    let outcome = mouse
        .apply(&state, &ApplyOptions::live_only())
        .expect("live apply");
    assert_eq!(outcome, ApplyOutcome::LiveOnly);
    assert_eq!(
        mouse.transport().writes,
        3,
        "passport SET + GET and one 070d packet"
    );
    assert_eq!(mouse.transport().sensitivity_magic(), [0; 4]);
}

#[test]
fn verification_failure_is_reported() {
    let mut mouse = attached();
    mouse.transport_mut().corrupt_next_commit = true;
    let state = MouseState {
        sensitivity: Sensitivity::with_dpi(3200),
        ..MouseState::default()
    };

    let error = mouse
        .apply(&state, &ApplyOptions::default())
        .expect_err("verify must fail");
    assert!(matches!(error, DeviceError::VerifyFailed { .. }), "{error}");
}

#[test]
fn brightness_roundtrip() {
    let mut mouse = attached();
    assert_eq!(mouse.read_brightness().expect("read"), 0);
    mouse.set_brightness(2).expect("set");
    assert_eq!(mouse.read_brightness().expect("read"), 2);
    assert!(mouse.set_brightness(9).is_err());
}

#[test]
fn blank_device_refuses_writes() {
    let mut mock = MockTransport::new();
    mock.passport = p91_protocol::Frame::zeroed();
    let mut mouse = Mouse::attach(mock).expect("attach");
    let state = MouseState::default();

    let error = mouse
        .apply(&state, &ApplyOptions::default())
        .expect_err("blank device must refuse");
    assert!(matches!(error, DeviceError::NotInitialized), "{error}");

    let forced = ApplyOptions {
        force: true,
        ..ApplyOptions::default()
    };
    let error = mouse.apply(&state, &forced).expect_err("no block address");
    assert!(matches!(error, DeviceError::Unsupported(_)), "{error}");
}

#[test]
fn raw_transaction_matches_the_protocol_plan() {
    // The plan is built in memory, so a dry run can print it without a device.
    let pages = PageSet::new(Sensitivity::with_dpi(400).to_page00().unwrap());
    let transaction = Transaction::apply(0x24, pages);
    assert_eq!(transaction.write_count(), 14);
    assert_eq!(transaction.read_count(), 3);
    assert_eq!(
        transaction.expected_magic(),
        Sensitivity::with_dpi(400).to_page00().unwrap().magic()
    );
}
