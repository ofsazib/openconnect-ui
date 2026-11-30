//! Task 023 T1, T2, T4, T5, T8, T9, T16, T17, T43: the Trusted network rule.

use std::time::{Duration, Instant};

use super::*;

fn ssid(text: &str) -> Ssid {
    Ssid::parse(text).unwrap()
}

fn settings(names: &[&str], flag: bool) -> AppSettings {
    AppSettings::default()
        .with_trusted(TrustedList::new(names.iter().map(|n| ssid(n)).collect()).unwrap())
        .with_disconnect_on_trusted(flag)
}

fn read(auth: LocationAuth, name: Option<&str>) -> WifiReading {
    WifiReading {
        auth,
        ssid: SsidRead::Read(name.map(ssid)),
    }
}

fn authorized(name: Option<&str>) -> WifiReading {
    read(LocationAuth::Authorized, name)
}

fn not_read(auth: LocationAuth) -> WifiReading {
    WifiReading {
        auth,
        ssid: SsidRead::NotRead,
    }
}

/// T1: each name shape, both sides of each boundary.
#[test]
fn ssid_parse_table() {
    let emoji32 = "😀".repeat(8);
    assert_eq!(emoji32.len(), 32);
    let over = format!("{}é", "a".repeat(31));
    assert_eq!(over.len(), 33);
    let cases: Vec<(String, Result<(), SsidError>)> = vec![
        (String::new(), Err(SsidError::Empty)),
        ("a".to_owned(), Ok(())),
        ("a".repeat(32), Ok(())),
        ("a".repeat(33), Err(SsidError::TooLong)),
        (emoji32, Ok(())),
        (over, Err(SsidError::TooLong)),
        ("a\u{7}".to_owned(), Err(SsidError::ControlChar)),
        ("\n".to_owned(), Err(SsidError::ControlChar)),
        ("\u{85}x".to_owned(), Err(SsidError::ControlChar)),
        ("\u{7f}".to_owned(), Err(SsidError::ControlChar)),
        ("Café".to_owned(), Ok(())),
        (" ".to_owned(), Ok(())),
    ];
    for (text, want) in cases {
        assert_eq!(Ssid::parse(&text).map(|_| ()), want, "{text:?}");
    }
}

/// T2: 50 names pass, the 51st is refused; a duplicate is refused; case differs.
#[test]
fn list_caps() {
    let fifty: Vec<Ssid> = (0..MAX_TRUSTED).map(|i| ssid(&format!("n{i}"))).collect();
    let list = TrustedList::new(fifty.clone()).unwrap();
    assert_eq!(list.len(), 50);
    assert_eq!(list.with(ssid("n50")), Err(SsidError::TooMany));
    let mut fifty_one = fifty;
    fifty_one.push(ssid("n50"));
    assert_eq!(TrustedList::new(fifty_one), Err(SsidError::TooMany));
    assert_eq!(
        TrustedList::new(vec![ssid("Home"), ssid("Home")]),
        Err(SsidError::Duplicate)
    );
    let two = TrustedList::new(vec![ssid("Home"), ssid("home")]).unwrap();
    assert_eq!(two.len(), 2);
    assert_eq!(two.with(ssid("Home")), Err(SsidError::Duplicate));
    assert_eq!(two.without(&ssid("Home")).len(), 1);
    assert_eq!(two.without(&ssid("absent")), two);
}

/// T4 (G3): the raw authorization values; an unknown value is never authorized.
#[test]
fn auth_from_raw() {
    assert_eq!(LocationAuth::from_raw(0), LocationAuth::NotDetermined);
    assert_eq!(LocationAuth::from_raw(1), LocationAuth::Restricted);
    assert_eq!(LocationAuth::from_raw(2), LocationAuth::Denied);
    assert_eq!(LocationAuth::from_raw(3), LocationAuth::Authorized);
    assert_eq!(LocationAuth::from_raw(4), LocationAuth::Authorized);
    for raw in [-1, 5, 99, i32::MAX, i32::MIN] {
        let a = LocationAuth::from_raw(raw);
        assert_eq!(a, LocationAuth::Unknown, "{raw}");
        assert!(!a.is_authorized());
        assert!(a.needs_note());
    }
    assert!(!LocationAuth::NotDetermined.needs_note());
    assert!(!LocationAuth::Authorized.needs_note());
    assert!(LocationAuth::Denied.needs_note());
    assert!(LocationAuth::Restricted.needs_note());
}

/// T5, T20: true only when authorized with a listed current name.
#[test]
fn on_trusted_table() {
    let s = settings(&["Home"], false);
    let home = ssid("Home");
    let cafe = ssid("Cafe");
    for raw in [0, 1, 2, 3, 99] {
        let auth = LocationAuth::from_raw(raw);
        for (current, listed) in [(None, false), (Some(&home), true), (Some(&cafe), false)] {
            let want = auth.is_authorized() && listed;
            assert_eq!(on_trusted(current, &s, auth.is_authorized()), want);
        }
    }
    assert!(!on_trusted(Some(&home), &AppSettings::default(), true));
}

/// T8: names match by exact bytes: emoji and CJK work; case and normalization differ.
#[test]
fn exact_match() {
    let s = settings(&["家😀", "Home", "é"], false);
    assert!(on_trusted(Some(&ssid("家😀")), &s, true));
    assert!(!on_trusted(Some(&ssid("home")), &s, true));
    assert!(on_trusted(Some(&ssid("\u{e9}")), &s, true));
    assert!(!on_trusted(Some(&ssid("e\u{301}")), &s, true));
}

/// T9: two networks with the same name are both trusted (Known limit 1).
#[test]
fn same_name_is_trusted() {
    let s = settings(&["Home"], false);
    let mut w = TrustWatch::new(&s);
    let now = Instant::now();
    let r = w.on_reading(authorized(Some("Home")), now).unwrap();
    assert!(r.on());
    assert_eq!(w.on_reading(authorized(Some("Home")), now), None);
}

/// T17, T43: no name in `Debug`; the three text functions are exact.
#[test]
fn debug_redacts() {
    let planted = "PlantedHomeNet-7f3a";
    let s = ssid(planted);
    let list = TrustedList::new(vec![s.clone()]).unwrap();
    let report = TrustReport {
        trusted: Some(s.clone()),
        auth: LocationAuth::Authorized,
        disconnect: true,
    };
    let settings = AppSettings::default().with_trusted(list.clone());
    let reading = WifiReading {
        auth: LocationAuth::Authorized,
        ssid: SsidRead::Read(Some(s.clone())),
    };
    let mut w = TrustWatch::new(&settings);
    w.on_reading(reading.clone(), Instant::now());
    for text in [
        format!("{s:?}"),
        format!("{list:?}"),
        format!("{report:?}"),
        format!("{settings:?}"),
        format!("{reading:?}"),
        format!("{w:?}"),
    ] {
        assert!(!text.contains(planted), "{text}");
    }
    assert_eq!(format!("{s:?}"), "Ssid(<redacted>)");
    assert_eq!(format!("{list:?}"), "TrustedList(1 networks)");
    assert_eq!(status_text(&s), format!("On trusted network — {planted}"));
    assert_eq!(row_text(&s), planted);
    assert_eq!(toml_string(&ssid("a\"b")), "'a\"b'");
    assert_eq!(toml_string(&ssid("Home")), "\"Home\"");
}

/// T16: every row of the `TrustWatch` table, and the plan's F1 shapes.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one table: each row and shape in turn"
)]
fn watch_table() {
    let t0 = Instant::now();
    let s = settings(&["A", "B"], true);
    let report = |trusted: Option<&str>, auth, disconnect| {
        Some(TrustReport {
            trusted: trusted.map(ssid),
            auth,
            disconnect,
        })
    };
    let auth = LocationAuth::Authorized;

    // The first reading always reports and is never a join.
    let mut w = TrustWatch::new(&s);
    assert_eq!(
        w.on_reading(authorized(Some("A")), t0),
        report(Some("A"), auth, false)
    );
    // A → A: no report.
    assert_eq!(w.on_reading(authorized(Some("A")), t0), None);
    // A → B (both listed): a join.
    assert_eq!(
        w.on_reading(authorized(Some("B")), t0),
        report(Some("B"), auth, true)
    );
    // Flag off: a join without disconnect.
    let mut off = TrustWatch::new(&settings(&["A", "B"], false));
    off.on_reading(authorized(Some("A")), t0);
    assert_eq!(
        off.on_reading(authorized(Some("B")), t0),
        report(Some("B"), auth, false)
    );

    // none → A: a join (Wi-Fi off / on).
    let mut w = TrustWatch::new(&s);
    w.on_reading(authorized(Some("A")), t0);
    assert_eq!(
        w.on_reading(authorized(None), t0),
        report(None, auth, false)
    );
    assert_eq!(
        w.on_reading(authorized(Some("A")), t0),
        report(Some("A"), auth, true)
    );

    // F1: A → failed read → A: verdict and baseline kept, no join.
    let mut w = TrustWatch::new(&s);
    w.on_reading(authorized(Some("A")), t0);
    assert_eq!(w.on_read_failed(), None);
    assert_eq!(w.on_read_failed(), None);
    assert_eq!(w.on_reading(authorized(Some("A")), t0), None);

    // F1: A → Denied (NotRead) → Authorized on A: no join; the verdict follows the auth.
    let mut w = TrustWatch::new(&s);
    w.on_reading(authorized(Some("A")), t0);
    assert_eq!(
        w.on_reading(not_read(LocationAuth::Denied), t0),
        report(None, LocationAuth::Denied, false)
    );
    assert_eq!(
        w.on_reading(authorized(Some("A")), t0),
        report(Some("A"), auth, false)
    );

    // F1: empty list on A → add B → read A → add A: never a join.
    let mut w = TrustWatch::new(&settings(&[], true));
    assert!(!w.want_ssid());
    assert_eq!(w.on_reading(not_read(auth), t0), report(None, auth, false));
    let (r, read_now) = w.on_settings(&settings(&["B"], true));
    assert_eq!(r, None);
    assert!(read_now);
    assert!(w.want_ssid());
    assert_eq!(w.on_reading(authorized(Some("A")), t0), None);
    let (r, read_now) = w.on_settings(&settings(&["B", "A"], true));
    assert_eq!(r, report(Some("A"), auth, false));
    assert!(!read_now);
    // Emptying the list clears the verdict and the baseline.
    let (r, _) = w.on_settings(&settings(&[], true));
    assert_eq!(r, report(None, auth, false));

    // F1: A → Lost → Back A (outside the grace): a join.
    let mut w = TrustWatch::new(&s);
    w.on_reading(authorized(Some("A")), t0);
    assert_eq!(w.on_lost(t0), report(None, auth, false));
    assert_eq!(
        w.on_reading(authorized(Some("A")), t0),
        report(Some("A"), auth, true)
    );

    // F1: A → Wake → read none at +2 s → read A: no join, verdict kept; Lost in the grace too.
    let mut w = TrustWatch::new(&s);
    w.on_reading(authorized(Some("A")), t0);
    w.on_wake(t0);
    assert_eq!(w.deadline(), Some(t0 + Duration::from_secs(2)));
    assert!(!w.poll(t0 + Duration::from_millis(1999)));
    assert!(w.poll(t0 + Duration::from_secs(2)));
    let t2 = t0 + Duration::from_secs(2);
    assert_eq!(w.on_reading(authorized(None), t2), None);
    assert_eq!(w.on_lost(t2), None);
    assert_eq!(w.on_reading(authorized(Some("A")), t2), None);
    // The grace's end is a read; a none read then counts.
    assert_eq!(w.deadline(), Some(t0 + WAKE_GRACE));
    assert!(
        !w.poll(
            (t0 + WAKE_GRACE)
                .checked_sub(Duration::from_millis(1))
                .unwrap()
        )
    );
    assert!(w.poll(t0 + WAKE_GRACE));
    assert_eq!(w.deadline(), None);
    assert_eq!(
        w.on_reading(authorized(None), t0 + WAKE_GRACE),
        report(None, auth, false)
    );

    // A failed start read: untrusted, reported once.
    let mut w = TrustWatch::new(&s);
    assert_eq!(
        w.on_read_failed(),
        report(None, LocationAuth::NotDetermined, false)
    );
    assert_eq!(w.on_read_failed(), None);

    // Lost while not authorized or with an empty list: as NotRead (no baseline).
    let mut w = TrustWatch::new(&s);
    w.on_reading(not_read(LocationAuth::Denied), t0);
    assert_eq!(w.on_lost(t0), None);
    assert_eq!(
        w.on_reading(authorized(Some("A")), t0),
        report(Some("A"), auth, false)
    );

    // Turning the flag on while on A is not a join.
    let mut w = TrustWatch::new(&settings(&["A"], false));
    w.on_reading(authorized(Some("A")), t0);
    let (r, _) = w.on_settings(&settings(&["A"], true));
    assert_eq!(r, None);

    // A Read made without authorization is never trusted.
    let mut w = TrustWatch::new(&s);
    assert_eq!(
        w.on_reading(read(LocationAuth::Denied, Some("A")), t0),
        report(None, LocationAuth::Denied, false)
    );
}

/// T22 at the core: events inside the window don't extend it.
#[test]
fn window_does_not_extend() {
    let t0 = Instant::now();
    let mut w = TrustWatch::new(&settings(&["A"], false));
    assert_eq!(w.deadline(), None);
    assert!(!w.poll(t0));
    w.on_changed(t0);
    w.on_changed(t0 + Duration::from_millis(500));
    w.on_changed(t0 + Duration::from_millis(1900));
    assert_eq!(w.deadline(), Some(t0 + DEBOUNCE));
    assert!(!w.poll(t0 + Duration::from_millis(1999)));
    assert!(w.poll(t0 + DEBOUNCE));
    assert!(!w.poll(t0 + DEBOUNCE));
}
