//! T01: the openconnect 9.21 fixture lines through `ocui_core::openconnect::parser`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::net::IpAddr;

use ocui_core::openconnect::{Parser, Signal, Stream};
use ocui_core::profile::Fingerprint;

const FIXTURE: &str = include_str!("fixtures/openconnect-9.21.txt");

enum Expect {
    None,
    Hint,
    Signal(Signal),
}

fn expect(text: &str) -> Expect {
    let pin = |p: &str| Fingerprint::try_from(p).unwrap();
    match text.split_once('=') {
        _ if text == "-" => Expect::None,
        _ if text == "Hint" || text == "TlsPassed" => Expect::Hint,
        _ if text == "AuthFailed" => Expect::Signal(Signal::AuthFailed),
        _ if text == "CookieRejected" => Expect::Signal(Signal::CookieRejected),
        Some(("Connected", ip)) => Expect::Signal(Signal::Connected {
            ip: ip.parse::<IpAddr>().unwrap(),
        }),
        Some(("CertUntrusted", p)) => Expect::Signal(Signal::CertUntrusted { pin: pin(p) }),
        Some(("CertMismatch", p)) => Expect::Signal(Signal::CertMismatch { pin: pin(p) }),
        _ => panic!("bad expect {text}"),
    }
}

#[test]
fn fixture_lines_yield_their_signal() {
    let mut out = Parser::new(Stream::Stdout);
    let mut err = Parser::new(Stream::Stderr);
    let (mut none_out, mut none_err, mut hints) = (0u64, 0u64, 0);
    let mut kinds = std::collections::BTreeSet::new();
    for row in FIXTURE.lines().filter(|l| !l.starts_with('#')) {
        let mut cols = row.splitn(3, '\t');
        let (stream, want, line) = (
            cols.next().unwrap(),
            cols.next().unwrap(),
            cols.next().unwrap(),
        );
        let (parser, none) = match stream {
            "out" => (&mut out, &mut none_out),
            "err" => (&mut err, &mut none_err),
            other => panic!("bad stream {other}"),
        };
        let got = parser.line(line.as_bytes());
        match expect(want) {
            Expect::None => {
                assert_eq!(got, None, "{row}");
                *none += 1;
            }
            Expect::Hint => {
                assert_eq!(got, None, "{row}");
                hints += 1;
            }
            Expect::Signal(s) => {
                kinds.insert(s.kind());
                assert_eq!(got, Some(s), "{row}");
            }
        }
    }
    assert_eq!(out.unrecognized_lines(), none_out);
    assert_eq!(err.unrecognized_lines(), none_err);
    assert!(none_out > 0 && none_err > 0);
    // The --servercert hint line and the TLS-passed line (task 013).
    assert_eq!(hints, 2);
    assert_eq!(
        kinds.into_iter().collect::<Vec<_>>(),
        vec![
            "AuthFailed",
            "CertMismatch",
            "CertUntrusted",
            "Connected",
            "CookieRejected"
        ]
    );
}
