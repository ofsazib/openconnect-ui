use std::net::{IpAddr, Ipv4Addr};

use proptest::prelude::*;

use super::*;

fn ip(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(a, b, c, d))
}

fn entry(name: &str, addrs: &[IpAddr], counters: Option<(u32, u32)>) -> IfEntry {
    IfEntry {
        name: name.to_owned(),
        addrs: addrs.to_vec(),
        counters: counters.map(|(rx, tx)| RawCounters { rx, tx }),
    }
}

fn sample(name: &str, rx: u32, tx: u32) -> IfSample {
    IfSample {
        name: IfName::parse(name).unwrap(),
        counters: RawCounters { rx, tx },
    }
}

/// T01 (AC2, §13 l.1): the utun entry holding the assigned IP is picked.
#[test]
fn find_sample_matches_the_assigned_ip() {
    let entries = [
        entry("en0", &[ip(10, 0, 0, 2)], Some((1, 1))),
        entry("utun3", &[ip(10, 8, 0, 5)], Some((7, 9))),
    ];
    let s = find_sample(&entries, ip(10, 8, 0, 5)).unwrap();
    assert_eq!(s.name.as_str(), "utun3");
    assert_eq!(s.counters, RawCounters { rx: 7, tx: 9 });
}

/// T02 (AC2): no match → `None`.
#[test]
fn find_sample_without_a_match_is_none() {
    let target = ip(10, 8, 0, 5);
    assert_eq!(
        find_sample(&[entry("utun3", &[ip(10, 8, 0, 6)], Some((1, 1)))], target),
        None
    );
    assert_eq!(
        find_sample(&[entry("utun3", &[target], None)], target),
        None
    );
    assert_eq!(find_sample(&[], target), None);
}

/// T03 (G2): only `utun` + 1..=5 ASCII digits passes; the default branch refuses every other
/// name, including one defined only here (`zz_test_if0`).
#[test]
fn only_utun_names_pass() {
    let target = ip(10, 8, 0, 5);
    for name in [
        "en0",
        "lo0",
        "utun",
        "utunX",
        "utun123456",
        "ipsec0",
        "UTUN1",
        " utun1",
        "utun1 ",
        "utun-1",
        "utun１",
        "zz_test_if0",
    ] {
        assert_eq!(IfName::parse(name), None, "{name}");
        assert_eq!(
            find_sample(&[entry(name, &[target], Some((1, 1)))], target),
            None,
            "{name}"
        );
    }
    for name in ["utun0", "utun99999"] {
        assert_eq!(IfName::parse(name).unwrap().as_str(), name);
        assert!(find_sample(&[entry(name, &[target], Some((1, 1)))], target).is_some());
    }
}

/// T04 (§8 wrap): deltas modulo 2³².
#[test]
fn counter_wraps_by_delta() {
    let mut c = Counter::new(false);
    c.observe(Some(sample("utun3", u32::MAX - 9, u32::MAX - 4)));
    c.observe(Some(sample("utun3", 5, 5)));
    assert_eq!(
        c.totals(),
        Totals {
            bytes_in: 15,
            bytes_out: 10
        }
    );
}

/// T05 (§2 reset at `Connected`): the first sample of a fresh session is the baseline.
#[test]
fn first_sample_is_the_baseline() {
    let mut c = Counter::new(false);
    c.observe(Some(sample("utun3", 1000, 2000)));
    assert_eq!(c.totals(), Totals::default());
    c.observe(Some(sample("utun3", 1500, 2100)));
    assert_eq!(
        c.totals(),
        Totals {
            bytes_in: 500,
            bytes_out: 100
        }
    );
}

/// T06 (§2 reattach): a reattached session counts from the interface's start.
#[test]
fn reattach_counts_from_the_interface() {
    let mut c = Counter::new(true);
    c.observe(Some(sample("utun3", 1000, 2000)));
    assert_eq!(
        c.totals(),
        Totals {
            bytes_in: 1000,
            bytes_out: 2000
        }
    );
}

/// T07 (§4c drop, Known limit 8): a lost interface keeps the totals; the next one found is a
/// new baseline (no 4 GiB jump for lower counters).
#[test]
fn lost_interface_keeps_totals_and_rebaselines() {
    let mut c = Counter::new(false);
    c.observe(Some(sample("utun3", 100, 100)));
    c.observe(Some(sample("utun3", 300, 200)));
    c.observe(None);
    assert_eq!(
        c.totals(),
        Totals {
            bytes_in: 200,
            bytes_out: 100
        }
    );
    c.observe(Some(sample("utun3", 10, 10)));
    assert_eq!(
        c.totals(),
        Totals {
            bytes_in: 200,
            bytes_out: 100
        }
    );
    c.observe(Some(sample("utun3", 20, 15)));
    assert_eq!(
        c.totals(),
        Totals {
            bytes_in: 210,
            bytes_out: 105
        }
    );
}

/// T08 (Known limit 8): another interface name is a new baseline.
#[test]
fn new_interface_name_is_a_new_baseline() {
    let mut c = Counter::new(true);
    c.observe(Some(sample("utun3", 100, 100)));
    c.observe(Some(sample("utun4", 5000, 5000)));
    assert_eq!(
        c.totals(),
        Totals {
            bytes_in: 100,
            bytes_out: 100
        }
    );
    c.observe(Some(sample("utun4", 5001, 5002)));
    assert_eq!(
        c.totals(),
        Totals {
            bytes_in: 101,
            bytes_out: 102
        }
    );
}

/// T09 (AC1, §13 l.1, D3): both sides of each unit boundary.
#[test]
fn format_bytes_unit_boundaries() {
    for (n, text) in [
        (0, "0 B"),
        (999, "999 B"),
        (1000, "1.0 KB"),
        (1049, "1.0 KB"),
        (1050, "1.1 KB"),
        (999_949, "999.9 KB"),
        (999_950, "1.0 MB"),
        (1_000_000, "1.0 MB"),
        (12_400_000, "12.4 MB"),
        (999_949_999, "999.9 MB"),
        (999_950_000, "1.0 GB"),
        (1_000_000_000_000, "1000.0 GB"),
        (u64::MAX, "18446744073.7 GB"),
    ] {
        assert_eq!(format_bytes(n), text, "{n}");
    }
}

/// Splits `text` into (value, unit base).
fn parse_back(text: &str) -> (f64, f64) {
    let (v, unit) = text.split_once(' ').unwrap();
    let base = match unit {
        "B" => 1.0,
        "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        other => panic!("unit {other}"),
    };
    (v.parse().unwrap(), base)
}

proptest! {
    /// T10 (D3): the unit is the largest whose rounded value is at least 1 (GB is the last), the
    /// value is below 1000 except in GB, and the text reads back within half a tenth.
    #[test]
    #[allow(clippy::cast_precision_loss, reason = "test: an approximate read-back")]
    fn proptest_format_bytes_round_trip_bounds(n in any::<u64>()) {
        let text = format_bytes(n);
        let (v, base) = parse_back(&text);
        if base < 1e9 {
            prop_assert!(v < 1000.0, "{text}");
        }
        if base > 1.0 {
            prop_assert!(v >= 1.0, "{text}");
        }
        let back = v * base;
        let err = (back - n as f64).abs();
        let tol = if base < 2.0 { 0.0 } else { 0.05 * base + 1e-6 * n as f64 };
        prop_assert!(err <= tol, "{n} → {text}");
    }
}

/// T11 (AC1, D6): the counter line's text.
#[test]
fn traffic_text_shape() {
    assert_eq!(
        traffic_text(Some(Totals {
            bytes_in: 12_400_000,
            bytes_out: 1_100_000
        })),
        "↓ 12.4 MB  ↑ 1.1 MB"
    );
    assert_eq!(traffic_text(None), "—");
}

/// `Debug` of an entry and a sample carries no address.
#[test]
fn debug_has_no_address() {
    let e = entry("utun3", &[ip(10, 8, 0, 5)], Some((1, 2)));
    assert!(!format!("{e:?}").contains("10.8.0.5"));
    assert_eq!(POLL_STEP, std::time::Duration::from_secs(5));
}

/// Task 045.02 T1 (AC 1): the card's traffic line and its AccessKit label.
#[test]
fn card_traffic_text_ac() {
    let t = Totals {
        bytes_in: 5_242_880,
        bytes_out: 1536,
    };
    assert_eq!(card_traffic_text(t), "↑ 1.5 KB  ↓ 5.0 MB");
    assert_eq!(card_traffic_label(t), "Sent 1.5 KB, received 5.0 MB");
}

/// Task 045.02 T2 (§4c, up to TB): `format_bytes_binary` on both sides of each unit boundary.
#[test]
fn format_bytes_binary_table() {
    const K: u64 = 1024;
    let rows: [(u64, &str); 12] = [
        (0, "0 B"),
        (1023, "1023 B"),
        (1024, "1.0 KB"),
        (1075, "1.0 KB"),
        (1076, "1.1 KB"),
        (1_048_524, "1023.9 KB"),
        (1_048_525, "1.0 MB"),
        (K * K * K, "1.0 GB"),
        (K * K * K * K, "1.0 TB"),
        (K * K * K * K * K, "1024.0 TB"),
        (u64::MAX, "16777216.0 TB"),
        (1536, "1.5 KB"),
    ];
    for (n, text) in rows {
        assert_eq!(format_bytes_binary(n), text, "{n}");
    }
}
