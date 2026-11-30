#![allow(
    clippy::assert_is_empty,
    reason = "test code: the vectors' Debug is printed by the assertion's message"
)]

use proptest::prelude::*;

use super::*;
use crate::reconnect::GiveUpReason;

const P: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

fn pid() -> ProfileId {
    ProfileId::parse(P).unwrap()
}

fn rec(ended_at: u64) -> SessionRecord {
    SessionRecord {
        profile_id: pid(),
        started_at: ended_at.saturating_sub(10),
        ended_at,
        bytes_in: 1,
        bytes_out: 2,
        end: EndKind::Disconnected,
    }
}

fn line(r: &SessionRecord) -> String {
    serde_json::to_string(r).unwrap()
}

const ALL_REASONS: [GiveUpReason; 11] = [
    GiveUpReason::TooManyFailures,
    GiveUpReason::BudgetExceeded,
    GiveUpReason::AuthFailed,
    GiveUpReason::CertUntrusted,
    GiveUpReason::CertMismatch,
    GiveUpReason::NoPassword,
    GiveUpReason::KeychainLocked,
    GiveUpReason::KeychainDenied,
    GiveUpReason::NoFingerprint,
    GiveUpReason::OtpNeeded,
    GiveUpReason::SignInNeeded,
];

/// The record's JSON shape (the file format).
#[test]
fn record_json_shape() {
    let r = SessionRecord {
        end: EndKind::GaveUp {
            reason: GiveUpKind::SignInNeeded,
        },
        ..rec(100)
    };
    assert_eq!(
        line(&r),
        format!(
            r#"{{"profile_id":"{P}","started_at":90,"ended_at":100,"bytes_in":1,"bytes_out":2,"end":{{"kind":"GaveUp","reason":"SignInNeeded"}}}}"#
        )
    );
    assert_eq!(
        line(&rec(5)),
        format!(
            r#"{{"profile_id":"{P}","started_at":0,"ended_at":5,"bytes_in":1,"bytes_out":2,"end":{{"kind":"Disconnected"}}}}"#
        )
    );
}

/// T36 (§8b 4 KiB cap): both sides of the line cap.
#[test]
fn line_cap_boundary() {
    let base = line(&rec(100));
    // Pad with spaces inside the JSON object (still valid JSON).
    let pad = |len: usize| {
        let mut l = base.clone();
        l.insert_str(1, &" ".repeat(len - base.len()));
        assert_eq!(l.len(), len);
        l
    };
    let ok = format!("{{\"version\":1}}\n{}\n", pad(MAX_LINE_BYTES));
    let d = decode(ok.as_bytes()).unwrap();
    assert_eq!((d.records.len(), d.skipped), (1, 0));
    let over = format!("{{\"version\":1}}\n{}\n", pad(MAX_LINE_BYTES + 1));
    let d = decode(over.as_bytes()).unwrap();
    assert_eq!((d.records.len(), d.skipped), (0, 1));
}

/// T37 (`GiveUpKind` closed): every policy reason maps to the same-named kind and back, and
/// round-trips through serde.
#[test]
fn give_up_kind_from_every_reason() {
    for r in ALL_REASONS {
        let k = GiveUpKind::from(r);
        assert_eq!(format!("{k:?}"), format!("{r:?}"));
        assert_eq!(k.reason(), r);
        let json = serde_json::to_string(&k).unwrap();
        assert_eq!(json, format!("\"{r:?}\""));
        assert_eq!(serde_json::from_str::<GiveUpKind>(&json).unwrap(), k);
    }
}

fn end_kind() -> impl Strategy<Value = EndKind> {
    prop_oneof![
        Just(EndKind::Disconnected),
        Just(EndKind::Dropped),
        Just(EndKind::Reconnected),
        Just(EndKind::Suspended),
        Just(EndKind::AgentQuit),
        (0..ALL_REASONS.len()).prop_map(|i| EndKind::GaveUp {
            reason: GiveUpKind::from(ALL_REASONS[i])
        }),
    ]
}

proptest! {
    /// T38: any records survive encode → decode unchanged.
    #[test]
    fn proptest_record_round_trip(
        rows in proptest::collection::vec(
            (any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>(), end_kind()),
            0..20,
        )
    ) {
        let records: Vec<SessionRecord> = rows
            .into_iter()
            .map(|(a, b, i, o, end)| SessionRecord {
                profile_id: ProfileId::new_v4(),
                started_at: a.min(b),
                ended_at: a.max(b),
                bytes_in: i,
                bytes_out: o,
                end,
            })
            .collect();
        let d = decode(encode(&records).as_bytes()).unwrap();
        prop_assert_eq!(d.records, records);
        prop_assert_eq!(d.skipped, 0);
    }
}

/// T40 (AC4, §13 l.4): at most 200 records kept, the oldest in file order removed.
#[test]
fn prune_keeps_last_200() {
    let wall = 1_000_000;
    let records: Vec<_> = (0..201).map(|i| rec(wall - 1000 + i)).collect();
    let (kept, removed) = prune(records.clone(), wall);
    assert_eq!(removed, 1);
    assert_eq!(kept, records[1..].to_vec());
    let (kept, removed) = prune(records[..200].to_vec(), wall);
    assert_eq!((kept.len(), removed), (200, 0));
}

/// T41 (AC4, §13 l.4): the 90-day boundary.
#[test]
fn prune_drops_older_than_90_days() {
    let wall = 100 * 86_400;
    for (ended, kept) in [
        (wall - 91 * 86_400, false),
        (wall - MAX_AGE_SECS, true),
        (wall - MAX_AGE_SECS - 1, false),
        (wall + 1000, true),
    ] {
        let (k, removed) = prune(vec![rec(ended)], wall);
        assert_eq!(k.len() == 1, kept, "{ended}");
        assert_eq!(removed == 0, kept);
    }
}

/// T42 (AC4, §13 l.4): every kind of corrupt line is skipped and counted; the lines around it
/// are read.
#[test]
fn corrupt_lines_are_skipped_and_counted() {
    let good = line(&rec(100));
    let bad_kind = good.replace("Disconnected", "Exploded");
    let bad_reason = line(&SessionRecord {
        end: EndKind::GaveUp {
            reason: GiveUpKind::AuthFailed,
        },
        ..rec(100)
    })
    .replace("AuthFailed", "Bored");
    let backwards = good.replace("\"started_at\":90", "\"started_at\":101");
    let missing = good.replace("\"bytes_in\":1,", "");
    let wrong_type = good.replace("\"bytes_in\":1", "\"bytes_in\":\"1\"");
    let bad_id = good.replace(P, "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAA1");
    let negative = good.replace("\"bytes_out\":2", "\"bytes_out\":-2");
    for bad in [
        b"not json".to_vec(),
        vec![0xff, 0xfe, b'{'],
        missing.into_bytes(),
        wrong_type.into_bytes(),
        backwards.into_bytes(),
        bad_kind.into_bytes(),
        bad_reason.into_bytes(),
        bad_id.into_bytes(),
        negative.into_bytes(),
    ] {
        let mut text = b"{\"version\":1}\n".to_vec();
        text.extend_from_slice(good.as_bytes());
        text.push(b'\n');
        text.extend_from_slice(&bad);
        text.push(b'\n');
        text.extend_from_slice(good.as_bytes());
        text.push(b'\n');
        let d = decode(&text).unwrap();
        assert_eq!(
            (d.records.len(), d.skipped),
            (2, 1),
            "{}",
            String::from_utf8_lossy(&bad)
        );
    }
    // Empty lines are ignored, not counted.
    let d = decode(format!("{{\"version\":1}}\n\n{good}\n\n").as_bytes()).unwrap();
    assert_eq!((d.records.len(), d.skipped), (1, 0));
}

/// First lines outside the closed list (review r1 security F1): each refuses the whole file.
/// The last row is a construct defined only here.
const REFUSED_HEADERS: [&[u8]; 16] = [
    br#"{"version":2}"#,
    br#"{"version":0}"#,
    br#"{ "version" : 2 }"#,
    br#"{"version":2,"compat":1}"#,
    br#"{"version":1,"x":1}"#,
    br#"{"version":"2"}"#,
    br#"{"version":"1"}"#,
    br#"{"version":4294967296}"#,
    br#"{"version":2.0}"#,
    br#"{"version":1.0}"#,
    br#"{"version":null}"#,
    br#"{"schema":2}"#,
    br#"{"version":2"#,
    b"garbage",
    b"\xff\xfe",
    br#"{"zz_test_header":1}"#,
];

/// T43 (D4, review r1 security F1): the first line's closed list: the exact v1 header reads on;
/// a valid record stands in for a missing header (counted once); every other first line refuses
/// the file.
#[test]
fn header_rules() {
    let good = line(&rec(100));
    let d = decode(format!("{good}\n{good}\n").as_bytes()).unwrap();
    assert_eq!((d.records.len(), d.skipped), (2, 1), "missing header");
    for header in [r#"{"version":1}"#, r#"{ "version" : 1 }"#] {
        let d = decode(format!("{header}\n{good}\n").as_bytes()).unwrap();
        assert_eq!((d.records.len(), d.skipped), (1, 0), "{header}");
    }
    for header in REFUSED_HEADERS {
        let mut text = header.to_vec();
        text.extend_from_slice(format!("\n{good}\n").as_bytes());
        assert_eq!(
            decode(&text),
            Err(HistoryError::UnknownHeader),
            "{}",
            String::from_utf8_lossy(header)
        );
    }
    // Over the line cap: refused too.
    let long = format!("{{\"version\":1{}}}", " ".repeat(MAX_LINE_BYTES));
    assert_eq!(
        decode(format!("{long}\n{good}\n").as_bytes()),
        Err(HistoryError::UnknownHeader)
    );
    // Empty lines before the header are not the first line.
    let d = decode(format!("\n\n{{\"version\":1}}\n{good}\n").as_bytes()).unwrap();
    assert_eq!((d.records.len(), d.skipped), (1, 0));
    assert_eq!(decode(b"").unwrap(), Decoded::default());
    assert_eq!(encode(&[]), "{\"version\":1}\n");
    assert_eq!(decode(encode(&[]).as_bytes()).unwrap(), Decoded::default());
}

/// T44 (AC6, §13 l.6, G1): a line with any field beyond the six — personal data or a field
/// defined only here — is refused by the schema and skipped by `decode`.
#[test]
fn record_refuses_extra_fields() {
    let good = line(&rec(100));
    for extra in [
        r#""ip":"10.8.0.5""#,
        r#""server":"vpn.example.com""#,
        r#""username":"alice""#,
        r#""ssid":"Home""#,
        r#""zz_test_field":1"#,
    ] {
        let bad = good.replacen('{', &format!("{{{extra},"), 1);
        assert!(
            serde_json::from_str::<SessionRecord>(&bad).is_err(),
            "{bad}"
        );
        let d = decode(format!("{{\"version\":1}}\n{bad}\n").as_bytes()).unwrap();
        assert_eq!((d.records.len(), d.skipped), (0, 1), "{bad}");
    }
    // Inside `end` too.
    let bad = good.replace(
        r#"{"kind":"Disconnected"}"#,
        r#"{"kind":"Disconnected","ssid":"Home"}"#,
    );
    assert!(
        serde_json::from_str::<SessionRecord>(&bad).is_err(),
        "{bad}"
    );
    let bad = line(&SessionRecord {
        end: EndKind::GaveUp {
            reason: GiveUpKind::AuthFailed,
        },
        ..rec(100)
    })
    .replace(
        r#""reason":"AuthFailed""#,
        r#""reason":"AuthFailed","ip":"10.8.0.5""#,
    );
    assert!(
        serde_json::from_str::<SessionRecord>(&bad).is_err(),
        "{bad}"
    );
    // A `reason` only on `GaveUp`, and never `null`; `GaveUp` needs one.
    for bad in [
        good.replace(
            r#"{"kind":"Disconnected"}"#,
            r#"{"kind":"Disconnected","reason":"AuthFailed"}"#,
        ),
        good.replace(
            r#"{"kind":"Disconnected"}"#,
            r#"{"kind":"Disconnected","reason":null}"#,
        ),
        good.replace(r#"{"kind":"Disconnected"}"#, r#"{"kind":"GaveUp"}"#),
        good.replace(
            r#"{"kind":"Disconnected"}"#,
            r#"{"kind":"GaveUp","reason":null}"#,
        ),
        good.replace(r#"{"kind":"Disconnected"}"#, "{}"),
    ] {
        assert!(
            serde_json::from_str::<SessionRecord>(&bad).is_err(),
            "{bad}"
        );
    }
}

/// T51 (AC5): newest first; ties by file position, later first.
#[test]
fn newest_first_order() {
    let records = [rec(10), rec(30), rec(20), rec(30)];
    assert_eq!(newest_first(&records), vec![3, 1, 2, 0]);
}
