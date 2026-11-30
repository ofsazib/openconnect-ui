//! Controller tests against a recording fake of [`PfOps`] (T5, T10a–T10h, T40 core part).

use std::cell::Cell;
use std::io;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use ocui_test_support::capture_logs;

use super::{ArmRequest, Controller, KillSwitchError, PfOps, ResolveFailed, StateRead};
use crate::killswitch::KillSwitchStatus;
use crate::killswitch::addr::{ArmHost, GatewaySet};
use crate::killswitch::pf::{PfCommand, PfError, PfOutput, Token};
use crate::killswitch::rules::{RuleInput, Rules, build};
use crate::killswitch::state::{BootId, StateRecord};
use crate::profile::ProfileId;

const BOOT: &str = "0d4a3c4e-8b1f-4c2a-9e3d-5f6a7b8c9d0e";
const OTHER_BOOT: &str = "11111111-2222-4333-8444-555555555555";
const PID: &str = "6f1c2d3e-4a5b-4c6d-8e7f-0a1b2c3d4e5f";
const PID2: &str = "7f1c2d3e-4a5b-4c6d-8e7f-0a1b2c3d4e5f";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Resolve,
    LanIfaces,
    Enable,
    Release(u64),
    Load(String),
    Flush,
    ReadState,
    WriteState(StateRecord),
    DeleteState,
    BootId,
}

/// Which pfctl command a configured failure applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Enable,
    Release,
    Load,
    Flush,
}

fn kind(c: PfCommand) -> Kind {
    match c {
        PfCommand::Enable => Kind::Enable,
        PfCommand::Release(_) => Kind::Release,
        PfCommand::Load => Kind::Load,
        PfCommand::Flush => Kind::Flush,
    }
}

struct Fake {
    calls: Vec<Call>,
    resolve: Result<Vec<IpAddr>, ResolveFailed>,
    lan: Vec<(IpAddr, IpAddr)>,
    fail: Vec<(Kind, PfError)>,
    bad_token: bool,
    next_token: u64,
    state: StateRead,
    write_fails: bool,
    delete_fails: bool,
    boot: Option<BootId>,
    now: Cell<Instant>,
    /// After this many calls, the clock jumps past every deadline.
    jump_after: Option<usize>,
}

impl Fake {
    fn new() -> Self {
        Self {
            calls: Vec::new(),
            resolve: Ok(vec![ip("203.0.113.7")]),
            lan: Vec::new(),
            fail: Vec::new(),
            bad_token: false,
            next_token: 100,
            state: StateRead::Absent,
            write_fails: false,
            delete_fails: false,
            boot: BootId::parse(BOOT),
            now: Cell::new(Instant::now()),
            jump_after: None,
        }
    }

    fn record(&mut self, c: Call) {
        self.calls.push(c);
        if self.jump_after == Some(self.calls.len()) {
            self.now.set(self.now.get() + Duration::from_secs(60));
        }
    }

    fn pf_calls(&self) -> Vec<Call> {
        self.calls
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    Call::Enable | Call::Release(_) | Call::Load(_) | Call::Flush
                )
            })
            .cloned()
            .collect()
    }
}

impl PfOps for Fake {
    fn resolve(
        &mut self,
        _host: &str,
        _port: u16,
        _d: Instant,
    ) -> Result<Vec<IpAddr>, ResolveFailed> {
        self.record(Call::Resolve);
        self.resolve.clone()
    }

    fn lan_ifaces(&mut self, _d: Instant) -> Vec<(IpAddr, IpAddr)> {
        self.record(Call::LanIfaces);
        self.lan.clone()
    }

    fn pf(
        &mut self,
        cmd: PfCommand,
        stdin: Option<&Rules>,
        _d: Instant,
    ) -> Result<PfOutput, PfError> {
        assert_eq!(stdin.is_some(), cmd.stdin(), "{cmd:?}");
        self.record(match cmd {
            PfCommand::Enable => Call::Enable,
            PfCommand::Release(t) => Call::Release(t.get()),
            PfCommand::Load => {
                Call::Load(stdin.map_or_else(String::new, |r| r.as_str().to_owned()))
            }
            PfCommand::Flush => Call::Flush,
        });
        if let Some((_, e)) = self.fail.iter().find(|(k, _)| *k == kind(cmd)) {
            return Err(*e);
        }
        if cmd == PfCommand::Enable {
            self.next_token += 1;
            let text = if self.bad_token {
                "pf enabled\n".to_owned()
            } else {
                format!("pf enabled\nToken : {}\n", self.next_token)
            };
            return Ok(PfOutput {
                stdout: Vec::new(),
                stderr: text.into_bytes(),
            });
        }
        Ok(PfOutput::default())
    }

    fn read_state(&mut self) -> StateRead {
        self.record(Call::ReadState);
        self.state.clone()
    }

    fn write_state(&mut self, record: &StateRecord) -> io::Result<()> {
        self.record(Call::WriteState(record.clone()));
        if self.write_fails {
            return Err(io::Error::other("write"));
        }
        self.state = StateRead::Valid(record.clone());
        Ok(())
    }

    fn delete_state(&mut self) -> io::Result<()> {
        self.record(Call::DeleteState);
        if self.delete_fails {
            return Err(io::Error::other("delete"));
        }
        self.state = StateRead::Absent;
        Ok(())
    }

    fn boot_id(&mut self, _d: Instant) -> Option<BootId> {
        self.record(Call::BootId);
        self.boot.clone()
    }

    fn now(&self) -> Instant {
        self.now.get()
    }
}

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn pid(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn req(host: &str) -> ArmRequest {
    ArmRequest {
        profile_id: pid(PID),
        host: ArmHost::parse(host).unwrap(),
        port: 443,
        allow_lan: false,
    }
}

fn rules_for(gws: &[&str], port: u16, lan: Option<Vec<crate::killswitch::LanNet>>) -> String {
    build(&RuleInput::Armed {
        gateways: GatewaySet::from_resolved(gws.iter().map(|g| ip(g))).unwrap(),
        port,
        lan,
    })
    .as_str()
    .to_owned()
}

fn safe_rules() -> String {
    build(&RuleInput::Safe).as_str().to_owned()
}

fn armed() -> Controller<Fake> {
    let mut c = Controller::new(Fake::new());
    c.arm(&req("vpn.example.com")).unwrap();
    c.ops_mut().calls.clear();
    c
}

fn written(c: &Controller<Fake>) -> Option<StateRecord> {
    match &c.ops().state {
        StateRead::Valid(r) => Some(r.clone()),
        _ => None,
    }
}

/// T10a: resolve → `-E` → state file (active, token) → `-f -`, before anything is spawned.
#[test]
fn arm_order() {
    let mut c = Controller::new(Fake::new());
    let out = c.arm(&req("vpn.example.com")).unwrap();
    assert_eq!(out.resolve, Some(ip("203.0.113.7")));
    let calls: Vec<Call> = c
        .ops()
        .calls
        .iter()
        .filter(|c| **c != Call::BootId)
        .cloned()
        .collect();
    let rec = written(&c).unwrap();
    assert_eq!(rec.token.get(), 101);
    assert_eq!(rec.boot_id, BootId::parse(BOOT));
    assert_eq!(rec.profile_id, Some(pid(PID)));
    assert_eq!(
        calls,
        [
            Call::Resolve,
            Call::Enable,
            Call::WriteState(rec),
            Call::Load(rules_for(&["203.0.113.7"], 443, None)),
        ]
    );
    assert_eq!(c.status(), KillSwitchStatus::Active);
}

#[test]
fn arm_with_an_ip_host_resolves_nothing_and_gets_no_resolve_flag() {
    let mut c = Controller::new(Fake::new());
    let out = c.arm(&req("198.51.100.4")).unwrap();
    assert_eq!(out.resolve, None);
    assert!(!c.ops().calls.contains(&Call::Resolve));
    assert!(
        c.ops()
            .calls
            .contains(&Call::Load(rules_for(&["198.51.100.4"], 443, None)))
    );
    let mut c = Controller::new(Fake::new());
    assert_eq!(c.arm(&req("0.0.0.0")), Err(KillSwitchError::NoGateway));
    assert_eq!(c.ops().pf_calls(), Vec::<Call>::new());
}

/// T10b: each failing step rolls back only what this arm took.
#[test]
fn arm_failure_each_step() {
    // resolve fails → no pf call
    let mut c = Controller::new(Fake::new());
    c.ops_mut().resolve = Err(ResolveFailed);
    assert_eq!(
        c.arm(&req("vpn.example.com")),
        Err(KillSwitchError::Resolve)
    );
    assert_eq!(c.ops().pf_calls(), Vec::<Call>::new());
    assert_eq!(c.status(), KillSwitchStatus::Inactive);

    // -E exits 1 → no write
    let mut c = Controller::new(Fake::new());
    c.ops_mut()
        .fail
        .push((Kind::Enable, PfError::Exit(Some(1))));
    assert_eq!(
        c.arm(&req("vpn.example.com")),
        Err(KillSwitchError::Pf(PfError::Exit(Some(1))))
    );
    assert_eq!(c.ops().pf_calls(), [Call::Enable]);
    assert!(written(&c).is_none());

    // bad token → nothing else
    let mut c = Controller::new(Fake::new());
    c.ops_mut().bad_token = true;
    assert_eq!(
        c.arm(&req("vpn.example.com")),
        Err(KillSwitchError::Pf(PfError::BadToken))
    );
    assert_eq!(c.ops().pf_calls(), [Call::Enable]);
    assert!(written(&c).is_none());

    // write fails → release the new token
    let mut c = Controller::new(Fake::new());
    c.ops_mut().write_fails = true;
    assert_eq!(c.arm(&req("vpn.example.com")), Err(KillSwitchError::State));
    assert_eq!(c.ops().pf_calls(), [Call::Enable, Call::Release(101)]);

    // load fails → flush, release, delete
    let mut c = Controller::new(Fake::new());
    c.ops_mut().fail.push((Kind::Load, PfError::Exit(Some(1))));
    assert_eq!(
        c.arm(&req("vpn.example.com")),
        Err(KillSwitchError::Pf(PfError::Exit(Some(1))))
    );
    let pf = c.ops().pf_calls();
    assert_eq!(pf[0], Call::Enable);
    assert!(matches!(pf[1], Call::Load(_)));
    assert_eq!(pf[2..], [Call::Flush, Call::Release(101)]);
    assert_eq!(c.ops().calls.last(), Some(&Call::DeleteState));
    assert!(written(&c).is_none());

    // load stalls (the runner reports TimedOut) → same rollback
    let mut c = Controller::new(Fake::new());
    c.ops_mut().fail.push((Kind::Load, PfError::TimedOut));
    assert_eq!(
        c.arm(&req("vpn.example.com")),
        Err(KillSwitchError::Pf(PfError::TimedOut))
    );
    assert!(written(&c).is_none());
    assert!(c.ops().pf_calls().contains(&Call::Release(101)));

    // deadline passed before the write (clock jumps after -E) → TimedOut, release
    let mut c = Controller::new(Fake::new());
    c.ops_mut().jump_after = Some(2);
    assert_eq!(
        c.arm(&req("vpn.example.com")),
        Err(KillSwitchError::TimedOut)
    );
    assert_eq!(c.ops().pf_calls(), [Call::Enable, Call::Release(101)]);
    assert!(written(&c).is_none());

    // deadline passed before the load → TimedOut, flush, release, delete
    let mut c = Controller::new(Fake::new());
    c.ops_mut().jump_after = Some(4);
    assert_eq!(
        c.arm(&req("vpn.example.com")),
        Err(KillSwitchError::TimedOut)
    );
    assert_eq!(
        c.ops().pf_calls(),
        [Call::Enable, Call::Flush, Call::Release(101)]
    );
    assert!(written(&c).is_none());
}

#[test]
fn every_failed_arm_leaves_status_inactive() {
    for setup in [
        |f: &mut Fake| f.resolve = Err(ResolveFailed),
        |f: &mut Fake| {
            f.fail
                .push((Kind::Enable, PfError::Spawn(io::ErrorKind::NotFound)));
        },
        |f: &mut Fake| f.write_fails = true,
        |f: &mut Fake| f.fail.push((Kind::Load, PfError::Exit(None))),
    ] {
        let mut c = Controller::new(Fake::new());
        setup(c.ops_mut());
        assert!(c.arm(&req("vpn.example.com")).is_err());
        assert_eq!(c.status(), KillSwitchStatus::Inactive);
    }
}

/// T10c: the same (Profile, host, port) reuses the stored gateways.
#[test]
fn arm_same_profile_reuses_addresses() {
    let mut c = armed();
    c.ops_mut().resolve = Err(ResolveFailed);
    let out = c.arm(&req("vpn.example.com")).unwrap();
    assert_eq!(out.resolve, Some(ip("203.0.113.7")));
    let pf = c.ops().pf_calls();
    assert_eq!(pf, [Call::Load(rules_for(&["203.0.113.7"], 443, None))]);
    assert!(!c.ops().calls.contains(&Call::Resolve));

    // allow_lan flipped: no resolve, LAN lines, record rewritten
    let lan = (ip("192.168.1.37"), ip("255.255.255.0"));
    c.ops_mut().lan = vec![lan];
    c.ops_mut().calls.clear();
    let mut r = req("vpn.example.com");
    r.allow_lan = true;
    c.arm(&r).unwrap();
    let net = crate::killswitch::LanNet::from_iface(lan.0, lan.1).unwrap();
    assert!(c.ops().calls.contains(&Call::Load(rules_for(
        &["203.0.113.7"],
        443,
        Some(vec![net])
    ))));
    assert!(!c.ops().calls.contains(&Call::Resolve));
    assert!(written(&c).unwrap().allow_lan);
    r.allow_lan = false;
    c.arm(&r).unwrap();
    assert!(!written(&c).unwrap().allow_lan);
}

#[test]
fn arm_other_profile_resolves_with_old_rules_up() {
    let other_id = ArmRequest {
        profile_id: pid(PID2),
        ..req("vpn.example.com")
    };
    let other_host = req("vpn2.example.com");
    let other_port = ArmRequest {
        port: 8443,
        ..req("vpn.example.com")
    };
    for r in [other_id, other_host, other_port] {
        let mut c = armed();
        let before = written(&c).unwrap();
        c.ops_mut().resolve = Err(ResolveFailed);
        assert_eq!(c.arm(&r), Err(KillSwitchError::Resolve));
        assert_eq!(c.ops().calls, [Call::Resolve]);
        assert_eq!(written(&c).unwrap(), before);
        assert_eq!(c.status(), KillSwitchStatus::Active);

        c.ops_mut().resolve = Ok(vec![ip("198.51.100.9")]);
        c.ops_mut().calls.clear();
        c.arm(&r).unwrap();
        assert_eq!(c.ops().calls[0], Call::Resolve);
        assert!(!c.ops().calls.contains(&Call::Enable));
        assert!(!c.ops().calls.contains(&Call::Flush));
        assert_eq!(written(&c).unwrap().profile_id, Some(r.profile_id));
        assert_eq!(written(&c).unwrap().port, r.port);
    }
}

#[test]
fn arm_while_active_with_a_failing_load_keeps_the_old_rules_and_file() {
    let mut c = armed();
    let before = written(&c).unwrap();
    c.ops_mut().fail.push((Kind::Load, PfError::Exit(Some(1))));
    assert!(c.arm(&req("vpn2.example.com")).is_err());
    assert_eq!(written(&c).unwrap(), before);
    assert!(!c.ops().calls.contains(&Call::Flush));
    assert_eq!(c.status(), KillSwitchStatus::Active);
}

#[test]
fn arm_after_restore_takes_the_reuse_key_from_the_file() {
    let mut c = armed();
    let file = c.ops().state.clone();
    let mut c2 = Controller::new(Fake::new());
    c2.ops_mut().state = file;
    c2.restore();
    c2.ops_mut().calls.clear();
    c2.ops_mut().resolve = Err(ResolveFailed);
    c2.arm(&req("vpn.example.com")).unwrap();
    assert!(!c2.ops().calls.contains(&Call::Resolve));
    let _ = c.clear();
}

/// T10d: clear flushes, releases, deletes.
#[test]
fn clear_flushes_releases_deletes() {
    let mut c = armed();
    c.clear().unwrap();
    assert_eq!(c.ops().pf_calls(), [Call::Flush, Call::Release(101)]);
    assert_eq!(c.ops().calls.last(), Some(&Call::DeleteState));
    assert_eq!(c.status(), KillSwitchStatus::Inactive);

    // flush fails → error, state kept, still Active
    let mut c = armed();
    c.ops_mut().fail.push((Kind::Flush, PfError::Exit(Some(1))));
    assert_eq!(c.clear(), Err(KillSwitchError::Pf(PfError::Exit(Some(1)))));
    assert!(written(&c).is_some());
    assert_eq!(c.status(), KillSwitchStatus::Active);

    // release fails → still Inactive
    let mut c = armed();
    c.ops_mut()
        .fail
        .push((Kind::Release, PfError::Exit(Some(1))));
    c.clear().unwrap();
    assert_eq!(c.status(), KillSwitchStatus::Inactive);
    assert!(written(&c).is_none());

    // delete fails → State, switch off
    let mut c = armed();
    c.ops_mut().delete_fails = true;
    assert_eq!(c.clear(), Err(KillSwitchError::State));
    assert_eq!(c.status(), KillSwitchStatus::Inactive);

    // inactive clear → flush only
    let mut c = Controller::new(Fake::new());
    c.clear().unwrap();
    assert_eq!(c.ops().calls, [Call::Flush]);
    c.clear().unwrap();
    assert_eq!(c.ops().calls, [Call::Flush, Call::Flush]);
}

fn file_record(token: u64, boot: Option<&str>) -> StateRecord {
    StateRecord {
        profile_id: Some(pid(PID)),
        host: ArmHost::parse("vpn.example.com"),
        gateways: Some(GatewaySet::from_resolved([ip("203.0.113.7")]).unwrap()),
        port: 443,
        allow_lan: false,
        token: Token::for_tests(token),
        boot_id: boot.and_then(BootId::parse),
    }
}

fn restored(state: StateRead, setup: impl FnOnce(&mut Fake)) -> Controller<Fake> {
    let mut f = Fake::new();
    f.state = state;
    setup(&mut f);
    let mut c = Controller::new(f);
    c.restore();
    c
}

/// T10e: restore for each `StateRead`, and each error outcome.
#[test]
fn restore_each_state_read() {
    // Valid, same boot → Enable, write (new token, boot), Load, Release(old)
    let c = restored(StateRead::Valid(file_record(7, Some(BOOT))), |_| {});
    let rec = written(&c).unwrap();
    assert_eq!(rec.token.get(), 101);
    assert_eq!(rec.boot_id, BootId::parse(BOOT));
    let calls: Vec<Call> = c
        .ops()
        .calls
        .iter()
        .filter(|c| **c != Call::BootId)
        .cloned()
        .collect();
    assert_eq!(
        calls,
        [
            Call::ReadState,
            Call::Enable,
            Call::WriteState(rec),
            Call::Load(rules_for(&["203.0.113.7"], 443, None)),
            Call::Release(7),
        ]
    );
    assert_eq!(c.status(), KillSwitchStatus::Active);

    // Valid, other boot / no boot id / unreadable boot id → no Release(old), one stale_token
    for (file_boot, current) in [
        (Some(OTHER_BOOT), BootId::parse(BOOT)),
        (None, BootId::parse(BOOT)),
        (Some(BOOT), None),
    ] {
        let cap = capture_logs();
        let c = restored(StateRead::Valid(file_record(7, file_boot)), |f| {
            f.boot = current.clone();
        });
        assert!(!c.ops().calls.contains(&Call::Release(7)), "{file_boot:?}");
        assert_eq!(cap.text().matches("stale_token").count(), 1);
        assert_eq!(c.status(), KillSwitchStatus::Active);
    }

    // Absent → Flush, Inactive
    let c = restored(StateRead::Absent, |_| {});
    assert_eq!(c.ops().calls, [Call::ReadState, Call::Flush]);
    assert_eq!(c.status(), KillSwitchStatus::Inactive);

    // Tampered → safe rules, fresh token, safe record; file token never released
    let c = restored(StateRead::Tampered, |_| {});
    assert_eq!(c.ops().pf_calls(), [Call::Enable, Call::Load(safe_rules())]);
    assert_eq!(
        written(&c).unwrap(),
        StateRecord::safe(Token::for_tests(101), BootId::parse(BOOT))
    );
    assert_eq!(c.status(), KillSwitchStatus::Active);

    // DirRefused → safe rules, no write
    let c = restored(StateRead::DirRefused, |_| {});
    assert_eq!(c.ops().pf_calls(), [Call::Enable, Call::Load(safe_rules())]);
    assert!(
        !c.ops()
            .calls
            .iter()
            .any(|c| matches!(c, Call::WriteState(_)))
    );
    assert_eq!(c.status(), KillSwitchStatus::Active);
}

/// T10e error rows (F4, D24, R1): status per row, file kept, the retry turns it `Active`.
#[test]
fn restore_error_rows_report_degraded_and_reload_retries() {
    type Setup = fn(&mut Fake);
    let rows: [(&str, Setup, KillSwitchStatus); 5] = [
        (
            "-E exit 1",
            |f| f.fail.push((Kind::Enable, PfError::Exit(Some(1)))),
            KillSwitchStatus::Degraded,
        ),
        (
            "bad token",
            |f| f.bad_token = true,
            KillSwitchStatus::Degraded,
        ),
        (
            "-E stall",
            |f| f.fail.push((Kind::Enable, PfError::TimedOut)),
            KillSwitchStatus::Degraded,
        ),
        (
            "-f - exit 1",
            |f| f.fail.push((Kind::Load, PfError::Exit(Some(1)))),
            KillSwitchStatus::Degraded,
        ),
        (
            "write error",
            |f| f.write_fails = true,
            KillSwitchStatus::Active,
        ),
    ];
    for (name, setup, status) in rows {
        let file = file_record(7, Some(BOOT));
        let mut c = restored(StateRead::Valid(file.clone()), setup);
        assert_eq!(c.status(), status, "{name}");
        if name != "-f - exit 1" && name != "write error" {
            assert_eq!(written(&c), Some(file.clone()), "{name}: file unchanged");
            assert!(
                !c.ops().calls.contains(&Call::Release(7)),
                "{name}: old token kept"
            );
        }
        // the failed step is retried by the next reload
        let f = c.ops_mut();
        f.fail.clear();
        f.bad_token = false;
        f.write_fails = false;
        f.calls.clear();
        c.reload().unwrap();
        assert_eq!(c.status(), KillSwitchStatus::Active, "{name}: retry");
        assert!(
            c.ops().calls.iter().any(|c| matches!(c, Call::Load(_))),
            "{name}"
        );
        let rec = written(&c).unwrap();
        assert_ne!(rec.token.get(), 7, "{name}: new token written");
        // nothing left to retry
        c.ops_mut().calls.clear();
        c.reload().unwrap();
        assert_eq!(c.ops().calls, Vec::<Call>::new(), "{name}");
        // KillSwitchOff releases what is held
        c.clear().unwrap();
        assert_eq!(c.status(), KillSwitchStatus::Inactive);
    }
}

#[test]
fn degraded_switch_is_retried_by_arm_too() {
    let mut c = restored(StateRead::Valid(file_record(7, Some(BOOT))), |f| {
        f.fail.push((Kind::Enable, PfError::Exit(Some(1))));
    });
    assert_eq!(c.status(), KillSwitchStatus::Degraded);
    c.ops_mut().fail.clear();
    c.arm(&req("vpn.example.com")).unwrap();
    assert_eq!(c.status(), KillSwitchStatus::Active);
    assert!(c.ops().calls.contains(&Call::Release(7)));
}

#[test]
fn clear_of_a_degraded_switch_releases_a_same_boot_file_token_only() {
    let mut c = restored(StateRead::Valid(file_record(7, Some(BOOT))), |f| {
        f.fail.push((Kind::Enable, PfError::Exit(Some(1))));
    });
    c.ops_mut().calls.clear();
    c.clear().unwrap();
    assert_eq!(c.ops().pf_calls(), [Call::Flush, Call::Release(7)]);
    let mut c = restored(StateRead::Valid(file_record(7, Some(OTHER_BOOT))), |f| {
        f.fail.push((Kind::Enable, PfError::Exit(Some(1))));
    });
    c.ops_mut().calls.clear();
    c.clear().unwrap();
    assert_eq!(c.ops().pf_calls(), [Call::Flush]);
}

/// T10f: Kick recomputes the LAN subnets only with `allow_lan`.
#[test]
fn reload_recomputes_lan() {
    let mut c = Controller::new(Fake::new());
    let mut r = req("vpn.example.com");
    r.allow_lan = true;
    c.ops_mut().lan = vec![(ip("192.168.1.37"), ip("255.255.255.0"))];
    c.arm(&r).unwrap();
    c.ops_mut().lan = vec![(ip("10.9.8.7"), ip("255.255.0.0"))];
    c.ops_mut().calls.clear();
    c.reload().unwrap();
    let net = crate::killswitch::LanNet::from_iface(ip("10.9.8.7"), ip("255.255.0.0")).unwrap();
    assert_eq!(
        c.ops().calls,
        [
            Call::LanIfaces,
            Call::Load(rules_for(&["203.0.113.7"], 443, Some(vec![net])))
        ]
    );
    // a failed reload keeps the old rules: still Active
    c.ops_mut().fail.push((Kind::Load, PfError::Exit(Some(1))));
    assert!(c.reload().is_err());
    assert_eq!(c.status(), KillSwitchStatus::Active);

    let mut c = armed();
    c.reload().unwrap();
    assert_eq!(c.ops().calls, Vec::<Call>::new());
    let mut c = Controller::new(Fake::new());
    c.reload().unwrap();
    assert_eq!(c.ops().calls, Vec::<Call>::new());
}

/// T10g: a refusal comes before the first pfctl run.
#[test]
fn refusal_before_first_pf_call() {
    let mut c = Controller::new(Fake::new());
    c.ops_mut().resolve = Ok(vec![ip("0.0.0.0"), ip("::"), ip("224.0.0.1")]);
    assert_eq!(
        c.arm(&req("vpn.example.com")),
        Err(KillSwitchError::NoGateway)
    );
    assert_eq!(c.ops().pf_calls(), Vec::<Call>::new());
    assert!(
        !c.ops()
            .calls
            .iter()
            .any(|c| matches!(c, Call::WriteState(_)))
    );
}

/// T10h: over every operation, only Enable, Release of its own tokens, Load and Flush run.
#[test]
fn never_disables_pf() {
    let mut c = restored(StateRead::Valid(file_record(7, Some(BOOT))), |_| {});
    c.arm(&req("vpn.example.com")).unwrap();
    c.reload().unwrap();
    c.clear().unwrap();
    c.arm(&req("vpn2.example.com")).unwrap();
    c.clear().unwrap();
    let own: Vec<u64> = vec![7, 101, 102];
    for call in c.ops().pf_calls() {
        match call {
            Call::Enable | Call::Load(_) | Call::Flush => {}
            Call::Release(t) => assert!(own.contains(&t), "{t}"),
            other => panic!("{other:?}"),
        }
    }
    let c = restored(StateRead::Tampered, |_| {});
    assert!(
        !c.ops()
            .pf_calls()
            .iter()
            .any(|c| matches!(c, Call::Release(_)))
    );
}

/// T5: the host text never reaches the rules or an argv.
#[test]
fn host_text_never_reaches_rules_or_argv() {
    let mut c = Controller::new(Fake::new());
    c.arm(&req("pass-all.example")).unwrap();
    for call in &c.ops().calls {
        if let Call::Load(text) = call {
            assert!(!text.contains("pass-all"), "{text}");
            assert!(!text.contains("example"));
        }
    }
    for c in [
        PfCommand::Enable,
        PfCommand::Load,
        PfCommand::Flush,
        PfCommand::Release(Token::for_tests(1)),
    ] {
        assert!(!c.argv().concat().contains("pass-all"));
    }
    for bad in ["a;b", "a b", "{x}", "pass all"] {
        assert!(ArmHost::parse(bad).is_none(), "{bad}");
    }
}

/// T40 (core part): the logs of arm, clear, restore and a tampered restore hold no host,
/// gateway address, LAN net or token.
#[test]
fn logs_hold_no_address_or_host() {
    let cap = capture_logs();
    let mut c = Controller::new(Fake::new());
    c.ops_mut().next_token = 4_242_420;
    c.ops_mut().lan = vec![(ip("192.168.77.5"), ip("255.255.255.0"))];
    let mut r = req("secret-host.example.com");
    r.allow_lan = true;
    c.arm(&r).unwrap();
    c.ops_mut()
        .fail
        .push((Kind::Release, PfError::Exit(Some(1))));
    c.clear().unwrap();
    let _ = restored(
        StateRead::Valid(file_record(987_654, Some(OTHER_BOOT))),
        |_| {},
    );
    let _ = restored(StateRead::Tampered, |_| {});
    let text = cap.text();
    assert!(text.contains("kill_switch_armed"), "{text}");
    assert!(text.contains("kill_switch_cleared"), "{text}");
    assert!(text.contains("kill_switch_restored"), "{text}");
    assert!(text.contains("kill_switch_state_refused"), "{text}");
    for planted in [
        "secret-host",
        "203.0.113.7",
        "192.168.77",
        "987654",
        "4242421",
    ] {
        assert!(!text.contains(planted), "{planted}: {text}");
    }
}
