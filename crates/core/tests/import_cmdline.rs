//! Task 033 T20–T34: the `openconnect` command-line reader.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fmt::Write as _;

use ocui_core::import::cmdline::{Kind, OPTIONS, parse_command_line};
use ocui_core::import::{FlagName, ImportError, ImportReport, Item, Shown, Why, check_candidate};
use ocui_core::profile::{Field, FieldError, PIN_PREFIX, ProfileInput, Reason};
use proptest::prelude::*;

const S: &str = "PLANTED-SECRET-033";

fn pin() -> String {
    format!("{PIN_PREFIX}{}A=", &"abcdefghij".repeat(5)[..42])
}

fn base() -> ProfileInput {
    ProfileInput {
        name: "vpn.example.com".into(),
        server_url: "vpn.example.com".into(),
        protocol: Some("anyconnect".into()),
        ..ProfileInput::default()
    }
}

fn one(line: &str) -> (ProfileInput, Vec<(Item, Why)>) {
    let r = parse_command_line(line).unwrap_or_else(|e| panic!("{line}: {e:?}"));
    assert_eq!(r.candidates().len(), 1, "{line}: {:?}", r.not_imported());
    (r.candidates()[0].input().clone(), rows(&r))
}

fn rows(r: &ImportReport) -> Vec<(Item, Why)> {
    r.not_imported()
        .iter()
        .map(|n| (n.item.clone(), n.why))
        .collect()
}

fn flag(name: &'static str) -> Item {
    Item::Flag(FlagName::Known(name))
}

/// Everything a report can show or log, as text.
fn shown(r: &ImportReport) -> String {
    let mut s = format!("{r:?}");
    for n in r.not_imported() {
        if let Item::Flag(f) = &n.item {
            s.push_str(f.text());
        }
        if let Item::Entry(e) | Item::File(e) | Item::Element(e) = &n.item {
            s.push_str(e.as_str());
        }
    }
    for c in r.candidates() {
        let i = c.input();
        write!(
            s,
            "{} {} {} {:?} {:?} {:?}",
            i.name, i.server_url, i.username, i.auth_group, i.protocol, i.server_fingerprint
        )
        .unwrap();
    }
    s
}

/// One row of T20: the line, the candidate, the `Not imported` rows.
type FormRow = (String, ProfileInput, Vec<(Item, Why)>);

/// T20 (AC2): each supported form.
#[test]
#[allow(clippy::too_many_lines, reason = "one table row per supported form")]
fn supported_command_line_forms() {
    let with = |f: fn(&mut ProfileInput)| {
        let mut i = base();
        f(&mut i);
        i
    };
    let staff = |i: &mut ProfileInput| i.server_url = "https://vpn.example.com/Staff".into();
    let table: Vec<FormRow> = vec![
        ("openconnect vpn.example.com".into(), base(), vec![]),
        ("sudo openconnect vpn.example.com".into(), base(), vec![]),
        (
            "/opt/homebrew/bin/openconnect vpn.example.com".into(),
            base(),
            vec![],
        ),
        (
            "openconnect --protocol=gp vpn.example.com".into(),
            with(|i| i.protocol = Some("gp".into())),
            vec![],
        ),
        (
            "openconnect --protocol gp vpn.example.com".into(),
            with(|i| i.protocol = Some("gp".into())),
            vec![],
        ),
        (
            "openconnect -u alice vpn.example.com".into(),
            with(|i| i.username = "alice".into()),
            vec![],
        ),
        (
            "openconnect -ualice vpn.example.com".into(),
            with(|i| i.username = "alice".into()),
            vec![],
        ),
        (
            "openconnect --user=alice vpn.example.com".into(),
            with(|i| i.username = "alice".into()),
            vec![],
        ),
        (
            "openconnect --user alice vpn.example.com".into(),
            with(|i| i.username = "alice".into()),
            vec![],
        ),
        (
            "openconnect --authgroup=Staff vpn.example.com".into(),
            with(|i| i.auth_group = Some("Staff".into())),
            vec![],
        ),
        (
            "openconnect --authgroup Staff vpn.example.com".into(),
            with(|i| i.auth_group = Some("Staff".into())),
            vec![],
        ),
        (
            "openconnect -g Staff vpn.example.com".into(),
            with(staff),
            vec![],
        ),
        (
            "openconnect -gStaff vpn.example.com".into(),
            with(staff),
            vec![],
        ),
        (
            "openconnect --usergroup=Staff vpn.example.com".into(),
            with(staff),
            vec![],
        ),
        (
            "openconnect --usergroup Staff vpn.example.com".into(),
            with(staff),
            vec![],
        ),
        (
            "openconnect -g /Staff vpn.example.com".into(),
            with(staff),
            vec![],
        ),
        (
            "openconnect -g Staff https://vpn.example.com/".into(),
            with(staff),
            vec![],
        ),
        (
            "openconnect -g Staff https://vpn.example.com/x".into(),
            with(|i| i.server_url = "https://vpn.example.com/x".into()),
            vec![(flag("--usergroup"), Why::ServerHasPath)],
        ),
        (
            "openconnect -u \"Alice Smith\" vpn.example.com".into(),
            with(|i| i.username = "Alice Smith".into()),
            vec![],
        ),
        (
            "openconnect '--authgroup=Two Words' vpn.example.com".into(),
            with(|i| i.auth_group = Some("Two Words".into())),
            vec![],
        ),
        (
            "openconnect --authgroup Two\\ Words vpn.example.com".into(),
            with(|i| i.auth_group = Some("Two Words".into())),
            vec![],
        ),
        (
            format!("openconnect --servercert {} vpn.example.com", pin()),
            ProfileInput {
                server_fingerprint: Some(pin()),
                ..base()
            },
            vec![],
        ),
        (
            format!("openconnect --servercert={} vpn.example.com", pin()),
            ProfileInput {
                server_fingerprint: Some(pin()),
                ..base()
            },
            vec![],
        ),
        (
            "openconnect --reconnect-timeout 60 vpn.example.com".into(),
            with(|i| i.reconnect_timeout_secs = Some(60)),
            vec![],
        ),
        (
            "openconnect --reconnect-timeout=60 vpn.example.com".into(),
            with(|i| i.reconnect_timeout_secs = Some(60)),
            vec![],
        ),
        (
            "openconnect -bvu alice vpn.example.com".into(),
            with(|i| i.username = "alice".into()),
            vec![
                (flag("--background"), Why::UnsupportedOption),
                (flag("--verbose"), Why::UnsupportedOption),
            ],
        ),
        ("openconnect -- vpn.example.com".into(), base(), vec![]),
        (
            "openconnect \\\n  -u alice \\\n  vpn.example.com".into(),
            with(|i| i.username = "alice".into()),
            vec![],
        ),
        (
            "openconnect -u alice \\\r\n vpn.example.com".into(),
            with(|i| i.username = "alice".into()),
            vec![],
        ),
    ];
    for (line, input, listed) in table {
        let (got, got_rows) = one(&line);
        assert_eq!(got, input, "{line}");
        assert_eq!(got_rows, listed, "{line}");
    }
}

/// The line for option `o` with value `v`, followed by the server.
fn with_option(o: &ocui_core::import::cmdline::Opt, v: &str) -> Vec<String> {
    let mut lines = Vec::new();
    if o.value {
        lines.push(format!("openconnect {} {v} vpn.example.com", o.long));
        lines.push(format!("openconnect {}={v} vpn.example.com", o.long));
        if let Some(c) = o.short {
            lines.push(format!("openconnect -{c} {v} vpn.example.com"));
            lines.push(format!("openconnect -{c}{v} vpn.example.com"));
        }
    } else {
        lines.push(format!("openconnect {} vpn.example.com", o.long));
        if let Some(c) = o.short {
            lines.push(format!("openconnect -{c} vpn.example.com"));
        }
    }
    lines
}

/// T21 (AC2): every unmapped option is listed by name and its value never kept.
#[test]
fn every_unmapped_option_listed_by_name_only() {
    let value = "PLANTED-021";
    for o in OPTIONS
        .iter()
        .filter(|o| matches!(o.kind, Kind::Secret | Kind::Other))
    {
        for line in with_option(o, value) {
            let r = parse_command_line(&line).unwrap();
            assert_eq!(r.candidates().len(), 1, "{line}");
            assert_eq!(r.candidates()[0].input(), &base(), "{line}");
            let why = if o.kind == Kind::Secret {
                Why::SecretOption
            } else {
                Why::UnsupportedOption
            };
            assert_eq!(rows(&r), [(flag(o.long), why)], "{line}");
            assert!(!shown(&r).contains(value), "{line}");
        }
    }
}

/// T22 (AC3): secret-bearing options: names only, values nowhere.
#[test]
fn secret_option_values_never_stored_shown_or_logged() {
    let lines = [
        "openconnect --passwd-on-stdin vpn.example.com".to_owned(),
        format!("openconnect --cookie={S} vpn.example.com"),
        format!("openconnect -C {S} vpn.example.com"),
        format!("openconnect -vC {S} vpn.example.com"),
        "openconnect --cookie-on-stdin vpn.example.com".to_owned(),
        format!("openconnect --token-secret {S} vpn.example.com"),
        format!("openconnect --script={S} vpn.example.com"),
        format!("openconnect -s {S} vpn.example.com"),
        "openconnect -S vpn.example.com".to_owned(),
        format!("openconnect -p {S} vpn.example.com"),
        format!("openconnect --key-password={S} vpn.example.com"),
        format!("openconnect --mca-key-password {S} vpn.example.com"),
        format!("openconnect -F f:p={S} vpn.example.com"),
        format!("openconnect --passwd {S} vpn.example.com"),
        format!("openconnect --passwdx={S} vpn.example.com"),
        format!("openconnect --cookiejar {S} vpn.example.com"),
        "openconnect --script=/tmp/x vpn.example.com".to_owned(),
    ];
    let logs = ocui_test_support::capture_logs();
    for line in &lines {
        let r = parse_command_line(line).unwrap();
        assert_eq!(r.candidates().len(), 1, "{line}");
        assert_eq!(r.candidates()[0].input().server_url, "vpn.example.com");
        assert!(!shown(&r).contains(S), "{line}");
        assert!(
            r.not_imported()
                .iter()
                .all(|n| n.why == Why::SecretOption || n.why == Why::UnsupportedOption),
            "{line}"
        );
        tracing::info!(event = "t22_control", rows = r.not_imported().len());
    }
    let text = logs.text();
    assert!(text.contains("t22_control"));
    assert!(!text.contains(S));
}

/// T23 (§8, Q3): server count, `--server` counted.
#[test]
fn server_count_rules() {
    assert_eq!(
        parse_command_line("openconnect a.example b.example").map(drop),
        Err(ImportError::MoreThanOneServer)
    );
    assert_eq!(
        parse_command_line("openconnect").map(drop),
        Err(ImportError::NoServer)
    );
    for line in [
        "openconnect --server=a.example",
        "openconnect --server a.example",
    ] {
        let (input, listed) = one(line);
        assert_eq!(input.server_url, "a.example", "{line}");
        assert_eq!(input.name, "a.example");
        assert!(listed.is_empty(), "{line}");
    }
    for line in [
        "openconnect --server=a.example b.example",
        "openconnect --server a.example --server b.example",
    ] {
        assert_eq!(
            parse_command_line(line).map(drop),
            Err(ImportError::MoreThanOneServer),
            "{line}"
        );
    }
    let r = parse_command_line("openconnect --server=-x").unwrap();
    assert_eq!(r.candidates(), []);
    assert_eq!(
        rows(&r),
        [(
            Item::CommandLine,
            Why::Invalid(FieldError::new(Field::ServerUrl, Reason::LeadingDash))
        )]
    );
    assert_eq!(
        parse_command_line("openconnect --server").map(drop),
        Err(ImportError::NoServer)
    );
}

/// T24 (§8b): shell metacharacters stay literal or refuse the line; nothing runs.
#[test]
fn shell_metacharacters_stay_literal_or_refuse() {
    let dir = tempfile::tempdir().unwrap();
    let pwned = dir.path().join("pwned");
    let line = format!("openconnect '$(touch {}).example.com'", pwned.display());
    let r = parse_command_line(&line).unwrap();
    assert_eq!(r.candidates(), []);
    assert_eq!(
        rows(&r),
        [(
            Item::CommandLine,
            Why::Invalid(FieldError::new(Field::ServerUrl, Reason::Whitespace))
        )]
    );
    let r = parse_command_line("openconnect '$(id).example.com'").unwrap();
    assert_eq!(
        rows(&r),
        [(
            Item::CommandLine,
            Why::Invalid(FieldError::new(Field::ServerUrl, Reason::BadHost))
        )]
    );
    assert!(!pwned.exists());
    assert_eq!(
        one("openconnect -u '$(id)' vpn.example.com").0.username,
        "$(id)"
    );
    assert_eq!(
        one("openconnect -u `id` vpn.example.com").0.username,
        "`id`"
    );
    for line in [
        "openconnect vpn.example.com; rm -rf /",
        "openconnect vpn.example.com | tee x",
        "openconnect a && openconnect b",
        "openconnect vpn.example.com 2>/dev/null",
        &format!("openconnect vpn.example.com<<<{S}"),
        "openconnect vpn.example.com 2>&1",
        "openconnect vpn.example.com &",
        "a && openconnect b",
        "openconnect -u $(id) vpn.example.com",
        "openconnect -u alice ( S ) vpn.example.com",
    ] {
        assert_eq!(
            parse_command_line(line).map(drop),
            Err(ImportError::ShellSyntax),
            "{line}"
        );
    }
}

/// T25 (§8b): size and control characters.
#[test]
fn paste_size_and_control_chars() {
    let head = "openconnect vpn.example.com ";
    let at = |n: usize| format!("{head}{}", "#".repeat(n - head.len()));
    assert_eq!(at(4096).len(), 4096);
    assert_eq!(one(&at(4096)).0, base());
    assert_eq!(
        parse_command_line(&at(4097)).map(drop),
        Err(ImportError::TooLarge)
    );
    assert_eq!(
        parse_command_line(&at(5120)).map(drop),
        Err(ImportError::TooLarge)
    );
    for bad in [
        "openconnect vpn\0.example.com",
        "openconnect \x1b vpn",
        "openconnect\r vpn",
    ] {
        assert_eq!(
            parse_command_line(bad).map(drop),
            Err(ImportError::ControlChar),
            "{bad:?}"
        );
    }
    assert_eq!(one("openconnect\tvpn.example.com\n").0, base());
}

/// T26 (§8b): a server `-x`.
#[test]
fn dash_server_refused() {
    let r = parse_command_line("openconnect -- -x").unwrap();
    assert_eq!(
        rows(&r),
        [(
            Item::CommandLine,
            Why::Invalid(FieldError::new(Field::ServerUrl, Reason::LeadingDash))
        )]
    );
    assert_eq!(
        parse_command_line("openconnect -x").map(drop),
        Err(ImportError::NoServer)
    );
}

/// T27: split errors and P1.
#[test]
fn quote_and_empty_refusals() {
    assert_eq!(
        parse_command_line("openconnect --user \"alice vpn").map(drop),
        Err(ImportError::MissingQuote)
    );
    for empty in ["", "   ", "# only a comment"] {
        assert_eq!(
            parse_command_line(empty).map(drop),
            Err(ImportError::Empty),
            "{empty:?}"
        );
    }
    for line in [
        "sudo",
        "vpn.example.com -u alice",
        "sudo -E openconnect vpn.example.com",
    ] {
        assert_eq!(
            parse_command_line(line).map(drop),
            Err(ImportError::NotOpenconnectCommand),
            "{line}"
        );
    }
    assert_eq!(
        parse_command_line("sudo openconnect").map(drop),
        Err(ImportError::NoServer)
    );
}

/// T28 (G2 default): options outside the table fail closed.
#[test]
fn unknown_options_fail_closed() {
    let r = parse_command_line(&format!("openconnect --t28-probe {S} vpn.example.com")).unwrap();
    assert_eq!(r.candidates()[0].input().server_url, "vpn.example.com");
    assert_eq!(
        parse_command_line(&format!("openconnect --t28-probe {S}")).map(drop),
        Err(ImportError::NoServer)
    );
    let r = parse_command_line(&format!("openconnect --t28-probe={S} vpn.example.com")).unwrap();
    assert_eq!(
        rows(&r),
        [(
            Item::Flag(FlagName::Unknown(Shown::new("--t28-probe"))),
            Why::UnsupportedOption
        )]
    );
    assert!(!shown(&r).contains(S));
    let r = parse_command_line(&format!("openconnect -Ü {S} vpn.example.com")).unwrap();
    assert_eq!(
        rows(&r),
        [(Item::Flag(FlagName::Unrecognised), Why::UnsupportedOption)]
    );
    assert!(!shown(&r).contains(S));
    let r = parse_command_line("openconnect --prot=gp vpn.example.com").unwrap();
    assert_eq!(r.candidates()[0].input(), &base());
    assert_eq!(
        rows(&r),
        [(
            Item::Flag(FlagName::Unknown(Shown::new("--prot"))),
            Why::UnsupportedOption
        )]
    );
    let r = parse_command_line("openconnect --Weird_Name=1 vpn.example.com").unwrap();
    assert_eq!(
        rows(&r),
        [(Item::Flag(FlagName::Unrecognised), Why::UnsupportedOption)]
    );
}

/// T29 (D7): `--servercert` values.
#[test]
fn servercert_values() {
    let (input, listed) = one("openconnect --servercert sha256:abcd vpn.example.com");
    assert_eq!(input, base());
    assert_eq!(listed, [(flag("--servercert"), Why::NotPinSha256)]);
    let r = parse_command_line("openconnect --servercert pin-sha256:bad vpn.example.com").unwrap();
    assert_eq!(
        rows(&r),
        [(
            Item::CommandLine,
            Why::Invalid(FieldError::new(Field::ServerFingerprint, Reason::BadFormat))
        )]
    );
}

/// T30 (AC4): a refused field is listed with the field.
#[test]
fn command_line_field_refusals() {
    for (line, field, reason) in [
        (
            "openconnect --protocol openvpn vpn.example.com",
            Field::Protocol,
            Reason::NotInList,
        ),
        (
            "openconnect --reconnect-timeout x vpn.example.com",
            Field::ReconnectTimeoutSecs,
            Reason::BadFormat,
        ),
        (
            "openconnect --reconnect-timeout=9 vpn.example.com",
            Field::ReconnectTimeoutSecs,
            Reason::OutOfRange,
        ),
        ("openconnect http://a", Field::ServerUrl, Reason::Scheme),
        (
            "openconnect -u -x vpn.example.com",
            Field::Username,
            Reason::LeadingDash,
        ),
        (
            "openconnect -g 'a b' vpn.example.com",
            Field::ServerUrl,
            Reason::Whitespace,
        ),
    ] {
        let r = parse_command_line(line).unwrap();
        assert_eq!(r.candidates(), [], "{line}");
        assert_eq!(
            rows(&r),
            [(
                Item::CommandLine,
                Why::Invalid(FieldError::new(field, reason))
            )],
            "{line}"
        );
    }
}

/// T31 (D15): the candidate's name.
#[test]
fn command_line_candidate_name() {
    assert_eq!(
        one("openconnect https://vpn.example.com:8443/x").0.name,
        "vpn.example.com:8443"
    );
    let long_host = format!("{}.{}.example", "a".repeat(50), "b".repeat(48));
    let name = one(&format!("openconnect {long_host}")).0.name;
    assert_eq!(name.chars().count(), 64);
    assert!(long_host.starts_with(&name));
}

/// A field getter (T33).
type Get = fn(&ProfileInput) -> String;

/// T33 (F3a): a mapped option given again: last wins, earlier listed.
#[test]
fn repeated_mapped_options_last_wins() {
    let p2 = format!("{PIN_PREFIX}{}E=", &"abcdefghij".repeat(5)[..42]);
    let table: Vec<(String, Get, &str, &'static str)> = vec![
        ("-u a -u b".into(), |i| i.username.clone(), "b", "--user"),
        (
            "--protocol gp --protocol nc".into(),
            |i| i.protocol.clone().unwrap(),
            "nc",
            "--protocol",
        ),
        (
            "--authgroup a --authgroup b".into(),
            |i| i.auth_group.clone().unwrap(),
            "b",
            "--authgroup",
        ),
        (
            "-g a --usergroup b".into(),
            |i| i.server_url.clone(),
            "https://vpn.example.com/b",
            "--usergroup",
        ),
        (
            format!("--servercert {} --servercert {p2}", pin()),
            |i| i.server_fingerprint.clone().unwrap(),
            &p2,
            "--servercert",
        ),
        (
            "--reconnect-timeout 60 --reconnect-timeout 70".into(),
            |i| i.reconnect_timeout_secs.unwrap().to_string(),
            "70",
            "--reconnect-timeout",
        ),
    ];
    for (opts, get, want, name) in table {
        let line = format!("openconnect {opts} vpn.example.com");
        let (input, listed) = one(&line);
        assert_eq!(get(&input), want, "{line}");
        assert_eq!(listed, [(flag(name), Why::Overridden)], "{line}");
    }
}

/// T34 (F3b, F6): secret-bearing prefixes and mid-token shell syntax refuse without the value.
#[test]
fn secret_bearing_prefixes_refused_without_values() {
    let logs = ocui_test_support::capture_logs();
    for (line, err) in [
        (
            format!("PASS={S} openconnect --passwd-on-stdin vpn.example.com"),
            ImportError::NotOpenconnectCommand,
        ),
        (
            format!("T34VAR={S} openconnect vpn.example.com"),
            ImportError::NotOpenconnectCommand,
        ),
        (
            format!("echo {S} | sudo openconnect --passwd-on-stdin vpn.example.com"),
            ImportError::ShellSyntax,
        ),
        (
            format!("openconnect vpn.example.com <<< {S}"),
            ImportError::ShellSyntax,
        ),
        (
            "openconnect --passwd-on-stdin vpn.example.com < pwfile".to_owned(),
            ImportError::ShellSyntax,
        ),
        (
            format!("openconnect -u alice<<<{S} vpn.example.com"),
            ImportError::ShellSyntax,
        ),
        (
            format!("openconnect -ualice<<<{S} vpn.example.com"),
            ImportError::ShellSyntax,
        ),
        (
            format!("openconnect --user=alice<<<{S} vpn.example.com"),
            ImportError::ShellSyntax,
        ),
        (
            format!("openconnect --authgroup=Staff<<<{S} vpn.example.com"),
            ImportError::ShellSyntax,
        ),
    ] {
        let got = parse_command_line(&line).unwrap_err();
        assert_eq!(got, err, "{line}");
        assert!(!format!("{got:?} {got}").contains(S));
        tracing::info!(event = "import_read", refused = got.tag());
    }
    let text = logs.text();
    assert!(text.contains("refused"));
    assert!(!text.contains(S));
}

/// T38 (round 2, sec F1): a line break passes only as a `\` continuation or at the end, so
/// nothing after a separating line break reaches a field; S is in no error, report or log.
#[test]
fn line_breaks_refuse_unless_continuation_or_trailing() {
    let logs = ocui_test_support::capture_logs();
    let refused = [
        format!("openconnect vpn.example.com -u\n{S}"),
        format!("openconnect -u\n{S} vpn.example.com"),
        format!("openconnect vpn.example.com --authgroup\n{S}"),
        format!("openconnect vpn.example.com --authgroup\r\n{S}"),
        format!("openconnect vpn.example.com --authgroup\n\n{S}\n"),
        format!("openconnect vpn.example.com -g\n{S}"),
        format!("openconnect vpn.example.com --usergroup\n{S}"),
        format!("openconnect --user=alice vpn.example.com\n{S}"),
        format!("openconnect vpn.example.com\n{S}"),
        format!("openconnect vpn.example.com # note\n{S}"),
        format!("openconnect -u 'alice\n{S}' vpn.example.com"),
        format!("openconnect -u \"alice\n{S}\" vpn.example.com"),
        format!("openconnect -u alice \\\\\n{S} vpn.example.com"),
        "openconnect -u alice\r\n vpn.example.com".to_owned(),
        format!("\n{S}\nopenconnect vpn.example.com"),
    ];
    for line in &refused {
        let got = parse_command_line(line).map(drop);
        assert_eq!(got, Err(ImportError::ShellSyntax), "{line:?}");
        let e = got.unwrap_err();
        assert!(!format!("{e:?} {e}").contains(S));
        tracing::info!(event = "import_read", refused = e.tag());
    }
    for (line, user) in [
        ("openconnect -u alice \\\n  vpn.example.com", "alice"),
        ("openconnect -u alice \\\r\n  vpn.example.com", "alice"),
        ("openconnect -u ali\\\nce vpn.example.com", "alice"),
        ("openconnect -u \"ali\\\nce\" vpn.example.com", "alice"),
        ("openconnect -u alice vpn.example.com\n", "alice"),
        ("openconnect -u alice vpn.example.com\r\n\n  \t\n", "alice"),
        ("openconnect -u alice vpn.example.com # note\n", "alice"),
    ] {
        assert_eq!(one(line).0.username, user, "{line:?}");
    }
    let text = logs.text();
    assert!(text.contains("refused"));
    assert!(!text.contains(S));
}

/// The unquoted ASCII characters the test expects to refuse the line (its own list, rule 5).
const T39_UNQUOTED_REFUSED: &str = "&();<>|";
/// The quoted or escaped ASCII characters the test expects to refuse the line.
const T39_QUOTED_REFUSED: &str = ";<>|";

/// T39 (round 2, sec F1, G2 default branch): every printable ASCII character, unquoted, in
/// single quotes and `\`-escaped, inside a username: the ones on the test's lists refuse the line
/// as shell syntax, every other one is kept as text.
#[test]
fn every_ascii_character_kept_or_refused_by_closed_list() {
    for b in 0x21_u8..=0x7e {
        let c = char::from(b);
        // Unquoted (`"`, `'` and `\` are quoting: covered below and by T20/T27).
        if !matches!(c, '"' | '\'' | '\\') {
            let line = format!("openconnect -u a{c}b vpn.example.com");
            let got = parse_command_line(&line);
            if T39_UNQUOTED_REFUSED.contains(c) {
                assert_eq!(got.map(drop), Err(ImportError::ShellSyntax), "{line}");
            } else {
                let r = got.unwrap_or_else(|e| panic!("{line}: {e:?}"));
                if let Some(cand) = r.candidates().first() {
                    assert_eq!(cand.input().username, format!("a{c}b"), "{line}");
                }
            }
        }
        // Single-quoted and escaped.
        let quoted = if c == '\'' {
            "openconnect -u \"a'b\" vpn.example.com".to_owned()
        } else {
            format!("openconnect -u 'a{c}b' vpn.example.com")
        };
        for line in [quoted, format!("openconnect -u a\\{c}b vpn.example.com")] {
            let got = parse_command_line(&line);
            if T39_QUOTED_REFUSED.contains(c) {
                assert_eq!(got.map(drop), Err(ImportError::ShellSyntax), "{line}");
            } else {
                let r = got.unwrap_or_else(|e| panic!("{line}: {e:?}"));
                if let Some(cand) = r.candidates().first() {
                    assert_eq!(cand.input().username, format!("a{c}b"), "{line}");
                }
            }
        }
    }
    // Double-quoted, plain and `\`-escaped inside `"…"` (round 3, r2 F1): `\` before `$` or
    // the backtick drops; before any other char it stays.
    for b in 0x21_u8..=0x7e {
        let c = char::from(b);
        if matches!(c, '"' | '\\') {
            continue;
        }
        let escaped_kept = if matches!(c, '$' | '`') {
            format!("a{c}b")
        } else {
            format!("a\\{c}b")
        };
        for (line, want) in [
            (
                format!("openconnect -u \"a{c}b\" vpn.example.com"),
                format!("a{c}b"),
            ),
            (
                format!("openconnect -u \"a\\{c}b\" vpn.example.com"),
                escaped_kept,
            ),
        ] {
            let got = parse_command_line(&line);
            if T39_QUOTED_REFUSED.contains(c) {
                assert_eq!(got.map(drop), Err(ImportError::ShellSyntax), "{line}");
            } else {
                let r = got.unwrap_or_else(|e| panic!("{line}: {e:?}"));
                if let Some(cand) = r.candidates().first() {
                    assert_eq!(cand.input().username, want, "{line}");
                }
            }
        }
    }
    for (line, want) in [
        ("openconnect -u \"a\\\"b\" vpn.example.com", "a\"b"),
        ("openconnect -u \"a\\\\b\" vpn.example.com", "a\\b"),
    ] {
        assert_eq!(one(line).0.username, want, "{line}");
    }
    // Non-ASCII text passes as a word; a quoted `&` passes (an auth group like `R&D`).
    assert_eq!(
        one("openconnect --authgroup Ventes-é vpn.example.com")
            .0
            .auth_group,
        Some("Ventes-é".into())
    );
    for line in [
        "openconnect --authgroup 'R&D' vpn.example.com",
        "openconnect --authgroup \"R&D\" vpn.example.com",
        "openconnect --authgroup R\\&D vpn.example.com",
    ] {
        assert_eq!(one(line).0.auth_group, Some("R&D".into()), "{line}");
    }
    for line in [
        format!("openconnect -u alice&{S} vpn.example.com"),
        "openconnect --authgroup R&D vpn.example.com".to_owned(),
    ] {
        assert_eq!(
            parse_command_line(&line).map(drop),
            Err(ImportError::ShellSyntax),
            "{line}"
        );
    }
}

/// T39b (round 2, sec F1): the lexer covers the `openconnect` token and the `sudo` before it.
#[test]
fn shell_syntax_in_the_command_token_refused() {
    for line in [
        format!("{S}|/usr/bin/openconnect vpn.example.com"),
        "x;/usr/local/bin/openconnect vpn.example.com".to_owned(),
        "x>/tmp/openconnect vpn.example.com".to_owned(),
        "x&&/opt/openconnect vpn.example.com".to_owned(),
        "x&openconnect vpn.example.com".to_owned(),
        "sudo;openconnect vpn.example.com".to_owned(),
        "sudo|openconnect vpn.example.com".to_owned(),
        "'x|'/usr/bin/openconnect vpn.example.com".to_owned(),
        "(openconnect vpn.example.com)".to_owned(),
    ] {
        let got = parse_command_line(&line).map(drop);
        assert_eq!(got, Err(ImportError::ShellSyntax), "{line}");
    }
}

proptest! {
    /// T32: the reader never panics; each candidate passes 001's field checks.
    #[test]
    fn command_line_parser_never_panics(line in "\\PC{0,512}") {
        if let Ok(r) = parse_command_line(&format!("openconnect {line}")) {
            for c in r.candidates() {
                prop_assert!(check_candidate(c.input()).is_ok());
            }
        }
        let _ = parse_command_line(&line);
    }
}

/// T41 (task 032): every imported Profile has the kill switch and `Allow local network` off.
#[test]
fn imported_profiles_have_kill_switch_off() {
    let xml = br#"<?xml version="1.0"?><AnyConnectProfile><ServerList><HostEntry><HostName>Work</HostName><HostAddress>vpn.example.com</HostAddress></HostEntry></ServerList></AnyConnectProfile>"#;
    let reports = [
        parse_command_line("openconnect --user alice vpn.example.com").unwrap(),
        ocui_core::import::xml::parse_anyconnect(xml).unwrap(),
    ];
    for r in &reports {
        assert!(!r.candidates().is_empty());
        for c in r.candidates() {
            assert!(!c.input().kill_switch);
            assert!(!c.input().allow_lan);
        }
    }
}
