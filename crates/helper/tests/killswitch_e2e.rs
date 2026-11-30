//! Task 032 T26, T26b, T28, T29, T45: the real Helper with `--test-killswitch-dir` (fake pfctl
//! and sysctl, a state directory owned by the test user) and a fake openconnect.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixStream;

use common::{
    Helper, NO_LOAD_DEADLINE_SECS, PROFILE_ID, READY_WAIT, connect_with, frame, profile_json,
    read_reply, send, send_raw,
};
use ocui_core::ipc::{Reply, Request, TunnelState};
use ocui_core::killswitch::state::encode;
use ocui_core::killswitch::{
    ANCHOR, ArmHost, BootId, GatewaySet, KillSwitchStatus, RuleInput, StateRecord, Token, rules,
};
use ocui_core::profile::ProfileId;
use ocui_test_support::budget;
use ocui_test_support::fake::FakeDir;
use ocui_test_support::fake_pf::{FAKE_BOOT_ID, FakePf};
use serde_json::json;

fn start(fake: &FakeDir, pf: &FakePf) -> Helper {
    let dir = pf.dir().to_str().unwrap().to_owned();
    Helper::start_with_pins(&fake.pins(), &["--test-killswitch-dir", &dir])
}

/// A session whose reads wait [`budget::TEST_WAIT`]: longer than the Helper's `Test`-config arm
/// wait plus the fake's `--version` deadline (the longest work before a reply here), so these
/// tests fail on the order of events, not on a read timeout.
fn session(h: &Helper) -> UnixStream {
    let s = h.session();
    s.set_read_timeout(Some(budget::TEST_WAIT)).unwrap();
    s
}

/// Round 4 (review r3 F1): the waits of these tests come from `budget`: the `--version`
/// deadline a Helper started with pins gets is `budget::VERSION_RUN`, and the `ready` wait is
/// `budget::TEST_WAIT`.
#[test]
fn e2e_waits_come_from_the_budget() {
    assert_eq!(
        NO_LOAD_DEADLINE_SECS,
        budget::VERSION_RUN.as_secs().to_string()
    );
    assert_eq!(READY_WAIT, budget::TEST_WAIT);
}

fn record(token: u64) -> StateRecord {
    StateRecord {
        profile_id: Some(ProfileId::parse(PROFILE_ID).unwrap()),
        host: ArmHost::parse("203.0.113.7"),
        gateways: Some(GatewaySet::from_resolved(["203.0.113.7".parse().unwrap()]).unwrap()),
        port: 443,
        allow_lan: false,
        token: Token::parse_decimal(&token.to_string()).unwrap(),
        boot_id: BootId::parse(FAKE_BOOT_ID),
    }
}

/// Writes a valid state file the way the Helper does: dir 0700, file 0600.
fn plant(pf: &FakePf, text: &str) {
    let dir = pf.dir().join("state");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let f = dir.join("killswitch.toml");
    fs::write(&f, text).unwrap();
    fs::set_permissions(&f, fs::Permissions::from_mode(0o600)).unwrap();
}

fn status(h: &Helper) -> (TunnelState, KillSwitchStatus) {
    let mut s = session(h);
    send(&mut s, &Request::Status {});
    match read_reply(&mut s) {
        Some(Reply::Status { state, kill_switch }) => (state, kill_switch),
        other => panic!("{other:?}"),
    }
}

fn kill_switch_off(h: &Helper) -> Option<Reply> {
    let mut s = session(h);
    send(&mut s, &Request::KillSwitchOff {});
    read_reply(&mut s)
}

fn pf_lines(pf: &FakePf) -> Vec<String> {
    pf.log()
        .into_iter()
        .filter(|l| l.starts_with("pfctl"))
        .collect()
}

fn load() -> String {
    format!("pfctl -a {ANCHOR} -f -")
}

fn flush() -> String {
    format!("pfctl -a {ANCHOR} -F rules")
}

fn ks_profile(name: &str, user: &str) -> serde_json::Value {
    let mut p = profile_json();
    p["name"] = json!(name);
    p["username"] = json!(user);
    p["server_url"] = json!("https://203.0.113.7");
    p["kill_switch"] = json!(true);
    p
}

/// T26 (AC4): with a state file, `-E`, the load and the old same-boot token's release happen
/// before `ready`; `Status` says `Active`.
#[test]
fn restart_restores_before_ready() {
    let fake = FakeDir::new(&[]);
    let pf = FakePf::new();
    plant(&pf, &encode(&record(7)));
    let h = start(&fake, &pf);
    let lines = pf_lines(&pf);
    assert_eq!(lines[0], "pfctl -E", "{lines:?}");
    assert!(lines.contains(&load()), "{lines:?}");
    assert!(lines.contains(&"pfctl -X 7".to_owned()), "{lines:?}");
    assert_eq!(status(&h).1, KillSwitchStatus::Active);
    let new = fs::read_to_string(pf.state_file()).unwrap();
    assert!(new.contains("token = \"101\""), "{new}");
}

/// T26 (AC4): without a state file a leftover anchor is flushed before `ready`; `Inactive`.
#[test]
fn restart_without_state_flushes() {
    let fake = FakeDir::new(&[]);
    let pf = FakePf::new();
    let h = start(&fake, &pf);
    assert_eq!(pf_lines(&pf), [flush()]);
    assert_eq!(status(&h).1, KillSwitchStatus::Inactive);
}

/// T26 (OS states crash / reboot, P8): SIGKILL and SIGTERM run no flush; a restart reloads.
#[test]
fn sigkill_keeps_rules_and_restart_reloads() {
    for sig in [
        nix::sys::signal::Signal::SIGKILL,
        nix::sys::signal::Signal::SIGTERM,
    ] {
        let fake = FakeDir::new(&[]);
        let pf = FakePf::new();
        plant(&pf, &encode(&record(7)));
        let mut h = start(&fake, &pf);
        h.signal(sig);
        let _ = h.wait();
        assert!(!pf_lines(&pf).contains(&flush()), "{sig:?}");
        assert!(pf.state_file().exists(), "{sig:?}");
        let loads = pf_lines(&pf).iter().filter(|l| **l == load()).count();
        let h2 = start(&fake, &pf);
        let again = pf_lines(&pf).iter().filter(|l| **l == load()).count();
        assert_eq!(again, loads + 1, "{sig:?}");
        assert_eq!(status(&h2).1, KillSwitchStatus::Active, "{sig:?}");
    }
}

/// T26 (F4, R1): a failing `-E` or load at start still serves, reports `Degraded` in `Status`
/// and as the stream's first `KillSwitchChanged`; `KillSwitchOff` still clears.
#[test]
fn restart_with_failing_pfctl_still_serves() {
    for key in ["E", "f"] {
        let fake = FakeDir::new(&[]);
        let pf = FakePf::new();
        plant(&pf, &encode(&record(7)));
        pf.fail(key, true);
        let h = start(&fake, &pf);
        assert_eq!(status(&h).1, KillSwitchStatus::Degraded, "{key}");
        let mut sub = session(&h);
        send(&mut sub, &Request::Subscribe {});
        assert!(matches!(
            read_reply(&mut sub),
            Some(Reply::StateChanged { .. })
        ));
        assert_eq!(
            read_reply(&mut sub),
            Some(Reply::KillSwitchChanged {
                kill_switch: KillSwitchStatus::Degraded
            }),
            "{key}"
        );
        pf.fail(key, false);
        assert_eq!(
            kill_switch_off(&h),
            Some(Reply::KillSwitchCleared {}),
            "{key}"
        );
        assert_eq!(
            read_reply(&mut sub),
            Some(Reply::KillSwitchChanged {
                kill_switch: KillSwitchStatus::Inactive
            }),
            "{key}"
        );
        assert!(!pf.state_file().exists(), "{key}");
    }
}

/// T26b (§8b Guard 2 through the binary): each tampered shape → the safe rules before `ready`,
/// `Active`, the file's token never released; `KillSwitchOff` clears.
#[test]
fn each_tampered_file_fails_closed() {
    type Shape = fn(&FakePf);
    let shapes: [(&str, Shape); 5] = [
        ("symlink", |pf| {
            let f = pf.state_file();
            let real = pf.dir().join("state").join("real");
            fs::rename(&f, &real).unwrap();
            symlink(&real, &f).unwrap();
        }),
        ("mode 0644", |pf| {
            fs::set_permissions(pf.state_file(), fs::Permissions::from_mode(0o644)).unwrap();
        }),
        ("extra key", |pf| {
            let text = format!("{}x = 1\n", fs::read_to_string(pf.state_file()).unwrap());
            fs::write(pf.state_file(), text).unwrap();
        }),
        ("hard link", |pf| {
            fs::hard_link(pf.state_file(), pf.dir().join("link")).unwrap();
        }),
        ("active = false", |pf| {
            let text = fs::read_to_string(pf.state_file())
                .unwrap()
                .replace("active = true", "active = false");
            fs::write(pf.state_file(), text).unwrap();
        }),
    ];
    let safe = rules::build(&RuleInput::Safe).as_str().to_owned();
    for (name, shape) in shapes {
        let fake = FakeDir::new(&[]);
        let pf = FakePf::new();
        plant(&pf, &encode(&record(7)));
        shape(&pf);
        let h = start(&fake, &pf);
        assert_eq!(pf.loads(), std::slice::from_ref(&safe), "{name}");
        assert!(!pf_lines(&pf).iter().any(|l| l == "pfctl -X 7"), "{name}");
        assert_eq!(status(&h).1, KillSwitchStatus::Active, "{name}");
        assert_eq!(
            kill_switch_off(&h),
            Some(Reply::KillSwitchCleared {}),
            "{name}"
        );
        assert!(!pf_lines(&pf).iter().any(|l| l == "pfctl -X 7"), "{name}");
        assert_eq!(status(&h).1, KillSwitchStatus::Inactive, "{name}");
    }
}

/// T28 (AC3): `KillSwitchOff` flushes, releases this process's token and deletes the file; a
/// subscriber gets `Inactive`; a second one flushes only.
#[test]
fn kill_switch_off_clears() {
    let fake = FakeDir::new(&[]);
    let pf = FakePf::new();
    plant(&pf, &encode(&record(7)));
    let h = start(&fake, &pf);
    let mut sub = session(&h);
    send(&mut sub, &Request::Subscribe {});
    assert!(matches!(
        read_reply(&mut sub),
        Some(Reply::StateChanged { .. })
    ));
    assert_eq!(
        read_reply(&mut sub),
        Some(Reply::KillSwitchChanged {
            kill_switch: KillSwitchStatus::Active
        })
    );
    let before = pf_lines(&pf).len();
    assert_eq!(kill_switch_off(&h), Some(Reply::KillSwitchCleared {}));
    assert_eq!(
        pf_lines(&pf)[before..],
        [flush(), "pfctl -X 101".to_owned()]
    );
    assert!(!pf.state_file().exists());
    assert_eq!(
        read_reply(&mut sub),
        Some(Reply::KillSwitchChanged {
            kill_switch: KillSwitchStatus::Inactive
        })
    );
    let before = pf_lines(&pf).len();
    assert_eq!(kill_switch_off(&h), Some(Reply::KillSwitchCleared {}));
    assert_eq!(pf_lines(&pf)[before..], [flush()]);
}

/// T28: a failing flush → `Refused { KillSwitchFailed }`, the switch stays on.
#[test]
fn kill_switch_off_with_a_failing_flush_is_refused() {
    let fake = FakeDir::new(&[]);
    let pf = FakePf::new();
    plant(&pf, &encode(&record(7)));
    let h = start(&fake, &pf);
    pf.fail("F", true);
    assert_eq!(
        kill_switch_off(&h),
        Some(Reply::Refused {
            error: ocui_core::ipc::TunnelError::KillSwitchFailed
        })
    );
    assert!(pf.state_file().exists());
    assert_eq!(status(&h).1, KillSwitchStatus::Active);
}

/// T29 (AC6, G4): every pfctl argv is one of the four shapes and holds no Profile value.
#[test]
fn pfctl_argv_holds_no_profile_value() {
    let fake = FakeDir::new(&[]);
    let pf = FakePf::new();
    let h = start(&fake, &pf);
    let mut s = session(&h);
    let body = connect_with(
        &ks_profile("PlantedName", "planted-user"),
        &json!({"Password": "pw"}),
    );
    send_raw(&mut s, &frame(body.as_bytes()));
    let r = read_reply(&mut s);
    assert!(
        matches!(r, Some(Reply::Connecting { .. })),
        "got {r:?}; pf log {:?}",
        pf.log()
    );
    let mut d = session(&h);
    send(&mut d, &Request::Disconnect {});
    let _ = read_reply(&mut d);
    let allowed = ["pfctl -E".to_owned(), load(), flush()];
    let lines = pf_lines(&pf);
    assert!(lines.contains(&"pfctl -E".to_owned()), "{lines:?}");
    for l in &lines {
        let ok = allowed.contains(l)
            || l.strip_prefix("pfctl -X ")
                .is_some_and(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()));
        assert!(ok, "{l}");
        for planted in ["Planted", "planted", "203.0.113.7"] {
            assert!(!l.contains(planted), "{l}");
        }
    }
    assert!(pf.loads()[0].contains("203.0.113.7"));
}

/// T45 (concurrency, P1): conn A's kill-switch `Connect` stalls at the load; conn B's
/// `KillSwitchOff` is queued behind it; once the gate opens A gets `Connecting`, B
/// `KillSwitchCleared`, and the flush comes after the load.
#[test]
fn off_during_arm_on_a_second_connection() {
    let fake = FakeDir::new(&[]);
    let pf = FakePf::new();
    let helper = start(&fake, &pf);
    pf.gate("f");
    let mut conn_a = session(&helper);
    let body = connect_with(&ks_profile("Work", "alice"), &json!({"Password": "pw"}));
    send_raw(&mut conn_a, &frame(body.as_bytes()));
    pf.wait_for_line("stalled f");
    let mut conn_b = session(&helper);
    send(&mut conn_b, &Request::KillSwitchOff {});
    pf.open_gate("f");
    let a = read_reply(&mut conn_a);
    assert!(
        matches!(a, Some(Reply::Connecting { .. })),
        "conn A got {a:?}; pf log {:?}",
        pf.log()
    );
    assert_eq!(read_reply(&mut conn_b), Some(Reply::KillSwitchCleared {}));
    let lines = pf_lines(&pf);
    let l = lines.iter().position(|x| *x == load()).unwrap();
    let f = lines.iter().rposition(|x| *x == flush()).unwrap();
    assert!(l < f, "{lines:?}");
    assert!(!pf.state_file().exists());
    assert_eq!(status(&helper).1, KillSwitchStatus::Inactive);
}
