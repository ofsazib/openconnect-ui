//! Tests of the session tracker (task 027): T16–T35, T39.

#![allow(
    clippy::assert_is_empty,
    clippy::unnecessary_wraps,
    reason = "test code: `is_empty` checks; view builders return the driver's `Option`"
)]

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use super::*;
use crate::ipc::{ExitKind, ExitReason, TunnelState};
use crate::reconnect::{GiveUpReason, ReconnectView};
use crate::traffic::{CounterLine, IfName, IfSample, RawCounters, Totals};

const P: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const Q: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const WALL: u64 = 1_000_000;
const SINCE: u64 = WALL - 100;

fn p() -> ProfileId {
    ProfileId::parse(P).unwrap()
}

fn q() -> ProfileId {
    ProfileId::parse(Q).unwrap()
}

fn ip1() -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(10, 8, 0, 5))
}

fn connected(id: ProfileId) -> TunnelState {
    TunnelState::Connected {
        profile_id: id,
        ip: ip1(),
        since: SINCE,
    }
}

fn exited(id: ProfileId, at: u64, was_connected: bool) -> TunnelState {
    TunnelState::Exited {
        profile_id: id,
        reason: ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        },
        at,
        was_connected,
    }
}

fn waiting(id: ProfileId, t0: Instant) -> Option<ReconnectView> {
    Some(ReconnectView::Waiting {
        profile_id: id,
        attempt: 1,
        until: t0,
    })
}

fn gave_up(r: GiveUpReason) -> Option<ReconnectView> {
    Some(ReconnectView::GaveUp {
        reason: r,
        attempts: 1,
    })
}

fn sample(rx: u32, tx: u32) -> IfSample {
    IfSample {
        name: IfName::parse("utun3").unwrap(),
        counters: RawCounters { rx, tx },
    }
}

/// A tracker with its clock: `t0` is the first `Connected`'s arrival (100 s after `since`).
struct H {
    t: Tracker,
    t0: Instant,
    writes: Vec<SessionRecord>,
    reads: Vec<ReadRequest>,
}

impl H {
    fn new() -> Self {
        Self {
            t: Tracker::new(),
            t0: Instant::now(),
            writes: Vec::new(),
            reads: Vec::new(),
        }
    }

    fn at(&self, secs: u64) -> Instant {
        self.t0 + Duration::from_secs(secs)
    }

    fn take(&mut self, fx: Vec<TrackerEffect>) {
        for f in fx {
            match f {
                TrackerEffect::Write(r) => self.writes.push(r),
                TrackerEffect::Read(r) => self.reads.push(r),
            }
        }
    }

    fn state_at(&mut self, s: &TunnelState, secs: u64) {
        let now = self.at(secs);
        let fx = self.t.on_state(s, false, now, WALL + secs);
        self.take(fx);
    }

    fn state(&mut self, s: &TunnelState) {
        self.state_at(s, 0);
    }

    fn decision(&mut self, id: ProfileId, at: u64, view: Option<ReconnectView>) {
        let fx = self.t.on_decision(id, at, view);
        self.take(fx);
    }

    fn view(&mut self, view: Option<ReconnectView>) {
        let fx = self.t.on_view(view);
        self.take(fx);
    }

    fn user(&mut self, step: UserStep) {
        let fx = self.t.on_user(step);
        self.take(fx);
    }

    fn quit(&mut self, secs: u64) {
        let now = self.at(secs);
        let fx = self.t.on_quit(now);
        self.take(fx);
    }

    /// Answers the last read with `s`.
    fn answer(&mut self, s: Option<IfSample>) {
        let token = self.reads.last().unwrap().token;
        self.t.on_sample(token, s);
    }

    fn tick(&mut self, secs_millis: u64) {
        let now = self.t0 + Duration::from_millis(secs_millis);
        let fx = self.t.on_tick(now);
        self.take(fx);
    }

    fn ends(&self) -> Vec<EndKind> {
        self.writes.iter().map(|r| r.end).collect()
    }
}

/// T16 (AC1, §13 l.2): reads only in `Open`; the 5 s step on both sides.
#[test]
fn poll_only_while_open() {
    let mut h = H::new();
    assert_eq!(h.t.next_poll(), None);
    h.tick(10_000);
    assert!(h.reads.is_empty());
    h.state(&connected(p()));
    assert_eq!(h.reads.len(), 1, "a read at Connected");
    assert_eq!(h.reads[0].ip, ip1());
    h.answer(Some(sample(1, 1)));
    assert_eq!(h.t.next_poll(), Some(h.at(5)));
    h.tick(4_999);
    assert_eq!(h.reads.len(), 1);
    h.tick(5_000);
    assert_eq!(h.reads.len(), 2);
    h.answer(Some(sample(2, 2)));
    // Every non-open state has no poll.
    h.state(&TunnelState::Disconnecting {});
    assert_eq!(h.t.next_poll(), None);
    h.tick(60_000);
    assert_eq!(h.reads.len(), 2);
    for s in [
        TunnelState::Idle {},
        TunnelState::Connecting { profile_id: p() },
        TunnelState::AwaitingOtp { profile_id: p() },
        exited(p(), WALL, false),
        TunnelState::Suspended {
            profile_id: p(),
            at: WALL,
        },
    ] {
        let mut h = H::new();
        h.state(&s);
        assert_eq!(h.t.next_poll(), None);
        h.tick(60_000);
        assert!(h.reads.is_empty());
    }
    // AwaitDecision and RunPending.
    let mut h = H::new();
    h.state(&connected(p()));
    h.answer(None);
    h.state(&exited(p(), WALL, true));
    assert_eq!(h.t.next_poll(), None);
    h.decision(p(), WALL, waiting(p(), h.t0));
    assert_eq!(h.t.kind(), "run_pending");
    assert_eq!(h.t.next_poll(), None);
}

/// T17 (§13 l.2): no second read while one is in flight; the next is 5 s after its start.
#[test]
fn no_second_read_while_one_is_in_flight() {
    let mut h = H::new();
    h.state(&connected(p()));
    h.tick(5_000);
    h.tick(10_000);
    h.tick(15_000);
    assert_eq!(h.reads.len(), 1);
    h.answer(Some(sample(1, 1)));
    assert_eq!(h.t.next_poll(), Some(h.at(5)));
    h.tick(15_000);
    assert_eq!(h.reads.len(), 2);
    h.answer(Some(sample(1, 1)));
    assert_eq!(h.t.next_poll(), Some(h.at(20)));
}

/// T18 (§8 two `Connected`): one session, counters continue, the next read asks the new IP.
#[test]
fn second_connected_continues_the_session() {
    let mut h = H::new();
    h.state(&connected(p()));
    h.answer(Some(sample(100, 100)));
    h.tick(5_000);
    h.answer(Some(sample(150, 120)));
    let ip2 = IpAddr::V4(Ipv4Addr::new(10, 8, 0, 9));
    h.state_at(
        &TunnelState::Connected {
            profile_id: p(),
            ip: ip2,
            since: SINCE + 50,
        },
        6,
    );
    assert!(h.writes.is_empty());
    h.tick(10_000);
    assert_eq!(h.reads.last().unwrap().ip, ip2);
    h.answer(Some(sample(170, 130)));
    assert_eq!(
        h.t.traffic(),
        Some(CounterLine::Totals(Totals {
            bytes_in: 70,
            bytes_out: 30
        }))
    );
    h.state_at(&TunnelState::Idle {}, 20);
    assert_eq!(h.writes.len(), 1);
    assert_eq!(h.writes[0].started_at, SINCE);
}

/// T19 (G4): a reading changes only the session whose read is in flight.
#[test]
fn stale_or_foreign_readings_are_refused() {
    let mut h = H::new();
    h.state(&connected(p()));
    let old = h.reads[0].token;
    h.answer(Some(sample(10, 10)));
    h.tick(5_000);
    // The old token (already answered) is refused.
    h.t.on_sample(old, Some(sample(1_000, 1_000)));
    assert_eq!(h.t.traffic(), Some(CounterLine::Totals(Totals::default())));
    assert!(h.t.next_poll().is_none(), "the new read is still in flight");
    // A token of an ended session.
    let ended = h.reads.last().unwrap().token;
    h.state(&TunnelState::Idle {});
    h.state(&connected(q()));
    h.t.on_sample(ended, Some(sample(5_000, 5_000)));
    assert_eq!(h.t.traffic(), Some(CounterLine::Dash));
    // No session at all.
    let mut h2 = H::new();
    h2.t.on_sample(old, Some(sample(1, 1)));
    assert_eq!(h2.t.traffic(), None);
}

/// One row of T20: its name, its steps and the end it writes.
type Case = (&'static str, Box<dyn Fn(&mut H)>, EndKind);

/// Runs `steps` on a fresh tracker that opened a session of `p` at t0 with 300/30 bytes.
fn after(steps: impl FnOnce(&mut H)) -> H {
    let mut h = H::new();
    h.state(&connected(p()));
    h.answer(Some(sample(100, 10)));
    h.tick(5_000);
    h.answer(Some(sample(400, 40)));
    steps(&mut h);
    h
}

/// T20 / T21 / T22 / T23 / T25 / T26 / T33 (AC3, §13 l.3): each transition writes exactly one
/// record with the right end, Profile, times and bytes.
#[test]
fn each_transition_writes_one_record() {
    let t_dis = |h: &mut H| {
        h.user(UserStep::Disconnect);
        h.state_at(&TunnelState::Disconnecting {}, 30);
        h.state_at(&TunnelState::Idle {}, 40);
    };
    let t_dis_other = |h: &mut H| {
        h.state_at(&TunnelState::Disconnecting {}, 30);
        h.state_at(&TunnelState::Idle {}, 40);
    };
    let t_idle = |h: &mut H| h.state_at(&TunnelState::Idle {}, 30);
    let t_drop = |h: &mut H| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        h.decision(p(), WALL + 30, None);
    };
    let t_reconnect = |h: &mut H| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        let w = waiting(p(), h.t0);
        h.decision(p(), WALL + 30, w);
        h.state_at(&TunnelState::Connecting { profile_id: p() }, 35);
        h.state_at(&connected(p()), 40);
    };
    let t_run_none = |h: &mut H| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        let w = waiting(p(), h.t0);
        h.decision(p(), WALL + 30, w);
        h.view(None);
    };
    let t_suspend = |h: &mut H| {
        h.state_at(&TunnelState::Disconnecting {}, 30);
        h.state_at(
            &TunnelState::Suspended {
                profile_id: p(),
                at: WALL + 31,
            },
            31,
        );
    };
    let t_other = |h: &mut H| h.state_at(&connected(q()), 30);
    let t_quit = |h: &mut H| h.quit(30);
    let cases: Vec<Case> = vec![
        ("user disconnect", Box::new(t_dis), EndKind::Disconnected),
        (
            "other disconnect",
            Box::new(t_dis_other),
            EndKind::Disconnected,
        ),
        (
            "idle without disconnecting",
            Box::new(t_idle),
            EndKind::Disconnected,
        ),
        ("drop, no run", Box::new(t_drop), EndKind::Dropped),
        (
            "drop, reconnected",
            Box::new(t_reconnect),
            EndKind::Reconnected,
        ),
        ("drop, run ended", Box::new(t_run_none), EndKind::Dropped),
        ("suspend", Box::new(t_suspend), EndKind::Suspended),
        ("other profile", Box::new(t_other), EndKind::Dropped),
        ("quit", Box::new(t_quit), EndKind::AgentQuit),
    ];
    for (name, steps, end) in cases {
        let h = after(|h| steps(h));
        assert_eq!(h.writes.len(), 1, "{name}");
        let r = h.writes[0];
        assert_eq!(r.end, end, "{name}");
        assert_eq!(r.profile_id, p(), "{name}");
        assert_eq!(r.started_at, SINCE, "{name}");
        // The session left `Connected` at 30 s after t0, which is 130 s after `since`.
        assert_eq!(r.ended_at, SINCE + 130, "{name}");
        assert_eq!((r.bytes_in, r.bytes_out), (300, 30), "{name}");
    }
}

/// T22 (AC3 010): the drop's end is the `Exited`'s arrival, not the decision's.
#[test]
fn drop_with_no_run_is_dropped() {
    let h = after(|h| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        assert!(h.writes.is_empty());
        h.decision(p(), WALL + 30, None);
    });
    assert_eq!(h.ends(), [EndKind::Dropped]);
    assert_eq!(h.writes[0].ended_at, SINCE + 130);
}

/// T23 (AC3 010): a policy reconnect writes `Reconnected` and opens a new session.
#[test]
fn drop_then_reconnect_is_reconnected() {
    let h = after(|h| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        let w = waiting(p(), h.t0);
        h.decision(p(), WALL + 30, w);
        h.view(Some(ReconnectView::Attempting {
            profile_id: p(),
            attempt: 1,
        }));
        h.state_at(&TunnelState::Connecting { profile_id: p() }, 35);
        h.state_at(&TunnelState::AwaitingOtp { profile_id: p() }, 36);
        h.state_at(&exited(p(), WALL + 37, false), 37);
        h.state_at(&connected(p()), 40);
        // The driver's `None` for that `Connected` comes after it: no second record.
        h.view(None);
    });
    assert_eq!(h.ends(), [EndKind::Reconnected]);
    assert!(h.t.is_open());
    assert_eq!(
        h.t.traffic(),
        Some(CounterLine::Dash),
        "a new session, no reading yet"
    );
}

/// T24 (AC3 010): every give-up reason, as the decision and as a later view.
#[test]
fn drop_then_give_up_is_gave_up() {
    for r in [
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
    ] {
        let want = EndKind::GaveUp {
            reason: GiveUpKind::from(r),
        };
        let h = after(|h| {
            h.state_at(&exited(p(), WALL + 30, true), 30);
            h.decision(p(), WALL + 30, gave_up(r));
        });
        assert_eq!(h.ends(), [want]);
        let h = after(|h| {
            h.state_at(&exited(p(), WALL + 30, true), 30);
            let w = waiting(p(), h.t0);
            h.decision(p(), WALL + 30, w);
            h.view(gave_up(r));
        });
        assert_eq!(h.ends(), [want]);
    }
}

/// T25 (AC3 010): a run that ends without a `Connected` is `Dropped`.
#[test]
fn run_ended_without_connect_is_dropped() {
    for decision in [
        Some(ReconnectView::Attempting {
            profile_id: p(),
            attempt: 1,
        }),
        Some(ReconnectView::Suspended { profile_id: p() }),
        Some(ReconnectView::Offline {
            profile_id: p(),
            attempt: 1,
        }),
    ] {
        let h = after(|h| {
            h.state_at(&exited(p(), WALL + 30, true), 30);
            h.decision(p(), WALL + 30, decision);
            h.state_at(&TunnelState::Idle {}, 40);
            h.view(None);
        });
        assert_eq!(h.ends(), [EndKind::Dropped]);
    }
}

/// T26 (AC3 014): sleep ends the session `Suspended`; the resumed one is new (a baseline).
#[test]
fn suspend_is_suspended_and_resume_is_new() {
    let mut h = after(|h| {
        h.state_at(&TunnelState::Disconnecting {}, 30);
        h.state_at(
            &TunnelState::Suspended {
                profile_id: p(),
                at: WALL + 31,
            },
            31,
        );
    });
    assert_eq!(h.ends(), [EndKind::Suspended]);
    h.state_at(&connected(p()), 100);
    h.answer(Some(sample(5_000, 5_000)));
    assert_eq!(h.t.traffic(), Some(CounterLine::Totals(Totals::default())));
    assert_eq!(h.writes.len(), 1);
}

/// T27 (AC3, §4c, F1): quit per state; a second quit writes nothing.
#[test]
fn quit_with_open_session_is_agent_quit() {
    let h = after(|h| {
        h.quit(30);
        h.quit(31);
    });
    assert_eq!(h.ends(), [EndKind::AgentQuit]);
    assert_eq!((h.writes[0].bytes_in, h.writes[0].bytes_out), (300, 30));
    let h = after(|h| {
        h.state_at(&TunnelState::Disconnecting {}, 30);
        h.quit(40);
    });
    assert_eq!(h.ends(), [EndKind::AgentQuit]);
    assert_eq!(h.writes[0].ended_at, SINCE + 130);
    let h = after(|h| {
        h.user(UserStep::Disconnect);
        h.quit(30);
    });
    assert_eq!(h.ends(), [EndKind::Disconnected]);
    let h = after(|h| {
        h.user(UserStep::Disconnect);
        h.state_at(&TunnelState::Disconnecting {}, 30);
        h.quit(40);
    });
    assert_eq!(h.ends(), [EndKind::Disconnected]);
    let h = after(|h| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        h.quit(40);
    });
    assert_eq!(h.ends(), [EndKind::Dropped]);
    let h = after(|h| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        let w = waiting(p(), h.t0);
        h.decision(p(), WALL + 30, w);
        h.quit(40);
    });
    assert_eq!(h.ends(), [EndKind::Dropped]);
    let mut h = H::new();
    h.quit(0);
    assert!(h.writes.is_empty());
}

/// T28 (§4c drop): the interface gone, the record keeps the last totals.
#[test]
fn drop_keeps_last_counters() {
    let h = after(|h| {
        h.tick(10_000);
        h.answer(None);
        h.state_at(&exited(p(), WALL + 30, true), 30);
        h.decision(p(), WALL + 30, None);
    });
    assert_eq!((h.writes[0].bytes_in, h.writes[0].bytes_out), (300, 30));
}

/// T29 (§8 clock): durations come from the monotonic clock; a wall clock set back changes
/// nothing.
#[test]
fn durations_use_monotonic_time() {
    let mut h = H::new();
    let t0 = h.t0;
    let fx = h.t.on_state(
        &TunnelState::Connected {
            profile_id: p(),
            ip: ip1(),
            since: 1000,
        },
        false,
        t0,
        1000,
    );
    h.take(fx);
    let fx = h.t.on_state(
        &TunnelState::Idle {},
        false,
        t0 + Duration::from_secs(600),
        10,
    );
    h.take(fx);
    assert_eq!((h.writes[0].started_at, h.writes[0].ended_at), (1000, 1600));
}

/// T30 (§2 reattach, Known limit 1): the first state since start counts from the interface's
/// start; a first `Exited` with no session writes nothing.
#[test]
fn first_state_connected_is_reattach() {
    let mut h = H::new();
    let t0 = h.t0;
    let fx = h.t.on_state(
        &TunnelState::Connected {
            profile_id: p(),
            ip: ip1(),
            since: WALL - 3600,
        },
        true,
        t0,
        WALL,
    );
    h.take(fx);
    h.answer(Some(sample(1000, 2000)));
    assert_eq!(
        h.t.traffic(),
        Some(CounterLine::Totals(Totals {
            bytes_in: 1000,
            bytes_out: 2000
        }))
    );
    h.quit(0);
    assert_eq!(h.writes[0].started_at, WALL - 3600);
    assert_eq!(h.writes[0].ended_at, WALL);
    let mut h = H::new();
    let fx = h.t.on_state(&exited(p(), WALL, true), true, h.t0, WALL);
    h.take(fx);
    h.decision(p(), WALL, None);
    assert!(h.writes.is_empty());
}

/// T31 (D1 order): a decision for another drop changes nothing.
#[test]
fn decision_for_another_drop_is_ignored() {
    let h = after(|h| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        h.decision(p(), WALL + 29, None);
        h.decision(q(), WALL + 30, None);
        assert_eq!(h.t.kind(), "await_decision");
    });
    assert!(h.writes.is_empty());
}

/// T32 (D1 order): views before the decision change nothing.
#[test]
fn views_before_the_decision_are_ignored() {
    let h = after(|h| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        h.view(None);
        h.view(gave_up(GiveUpReason::AuthFailed));
        assert_eq!(h.t.kind(), "await_decision");
        h.decision(p(), WALL + 30, None);
    });
    assert_eq!(h.ends(), [EndKind::Dropped]);
}

/// T33 (AC3): `Connected` of another Profile ends the session `Dropped`.
#[test]
fn connected_other_profile_ends_as_dropped() {
    let h = after(|h| h.state_at(&connected(q()), 30));
    assert_eq!(h.ends(), [EndKind::Dropped]);
    assert!(h.t.is_open());
    let h = after(|h| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        let w = waiting(p(), h.t0);
        h.decision(p(), WALL + 30, w);
        h.state_at(&connected(q()), 40);
    });
    assert_eq!(h.ends(), [EndKind::Dropped]);
    let h = after(|h| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        h.state_at(&connected(q()), 40);
    });
    assert_eq!(h.ends(), [EndKind::Dropped]);
}

/// T34 (AC3 missed ends, F1): teardown cause × end.
#[test]
fn teardown_cause_rows() {
    let ends: Vec<(&str, TunnelState)> = vec![
        ("idle", TunnelState::Idle {}),
        (
            "suspended",
            TunnelState::Suspended {
                profile_id: p(),
                at: WALL,
            },
        ),
        ("exited true", exited(p(), WALL + 40, true)),
        ("exited false", exited(p(), WALL + 40, false)),
        ("connecting", TunnelState::Connecting { profile_id: p() }),
        ("awaiting otp", TunnelState::AwaitingOtp { profile_id: p() }),
        ("connected p", connected(p())),
        ("connected q", connected(q())),
    ];
    // (cause User via Disconnecting, Other via Disconnecting, user flag with no Disconnecting)
    for (name, end) in &ends {
        let expect_user = match *name {
            "suspended" => Some(EndKind::Suspended),
            _ => Some(EndKind::Disconnected),
        };
        let expect_other = match *name {
            "idle" => Some(EndKind::Disconnected),
            "suspended" => Some(EndKind::Suspended),
            "exited true" => None, // AwaitDecision
            _ => Some(EndKind::Dropped),
        };
        let user = after(|h| {
            h.user(UserStep::Disconnect);
            h.state_at(&TunnelState::Disconnecting {}, 30);
            // A step in `Closing` keeps the cause.
            h.user(UserStep::Connect);
            h.state_at(end, 40);
        });
        assert_eq!(
            user.ends(),
            expect_user.into_iter().collect::<Vec<_>>(),
            "user {name}"
        );
        let other = after(|h| {
            h.state_at(&TunnelState::Disconnecting {}, 30);
            h.user(UserStep::Disconnect);
            h.state_at(end, 40);
        });
        assert_eq!(
            other.ends(),
            expect_other.into_iter().collect::<Vec<_>>(),
            "other {name}"
        );
        if *name == "exited true" {
            assert_eq!(other.t.kind(), "await_decision");
        }
        // The user flag with no `Disconnecting` seen (connected p continues the session).
        let flag = after(|h| {
            h.user(UserStep::Disconnect);
            h.state_at(end, 40);
        });
        let expect_flag = match *name {
            "suspended" => vec![EndKind::Suspended],
            "connected p" => vec![],
            _ => vec![EndKind::Disconnected],
        };
        assert_eq!(flag.ends(), expect_flag, "flag {name}");
    }
    // `Connect` / `Cancel` in `Open` change nothing.
    let h = after(|h| {
        h.user(UserStep::Connect);
        h.user(UserStep::Cancel);
        h.state_at(&exited(p(), WALL + 30, true), 30);
        assert_eq!(h.t.kind(), "await_decision");
        h.decision(p(), WALL + 30, None);
    });
    assert_eq!(h.ends(), [EndKind::Dropped]);
}

/// T35 (no personal data in logs): the tracker's log lines carry the Profile id and end kinds,
/// never the IP; `ReadRequest`'s `Debug` hides it.
#[test]
fn tracker_logs_carry_no_ip() {
    let captured = ocui_test_support::capture_logs();
    let h = after(|h| {
        h.state_at(&TunnelState::Disconnecting {}, 30);
        h.state_at(&TunnelState::Idle {}, 40);
    });
    let logs = captured.text();
    assert!(logs.contains("history_session"), "{logs}");
    assert!(logs.contains(P), "{logs}");
    assert!(logs.contains("disconnected"), "{logs}");
    assert!(!logs.contains("10.8.0.5"), "{logs}");
    assert!(!format!("{:?}", h.reads[0]).contains("10.8.0.5"));
}

/// T39 (D1 domain ruling): a user step after a drop ends it `Dropped` in every arrival order.
#[test]
fn user_connect_after_drop_is_dropped() {
    type Steps = Box<dyn Fn(&mut H)>;
    let orders: Vec<(&str, Steps)> = vec![
        (
            "a: decision, step, view, connecting, connected",
            Box::new(|h: &mut H| {
                let w = waiting(p(), h.t0);
                h.decision(p(), WALL + 30, w);
                h.user(UserStep::Connect);
                h.view(None);
                h.state_at(&TunnelState::Connecting { profile_id: p() }, 35);
                h.state_at(&connected(p()), 40);
            }),
        ),
        (
            "b: decision, step, connected, view",
            Box::new(|h: &mut H| {
                let w = waiting(p(), h.t0);
                h.decision(p(), WALL + 30, w);
                h.user(UserStep::Connect);
                h.state_at(&connected(p()), 40);
                h.view(None);
            }),
        ),
        (
            "c: step, connected, decision",
            Box::new(|h: &mut H| {
                h.user(UserStep::Connect);
                h.state_at(&connected(p()), 40);
                let w = waiting(p(), h.t0);
                h.decision(p(), WALL + 30, w);
                h.view(None);
            }),
        ),
        (
            "d: step, decision, connected",
            Box::new(|h: &mut H| {
                h.user(UserStep::Connect);
                let w = waiting(p(), h.t0);
                h.decision(p(), WALL + 30, w);
                h.state_at(&connected(p()), 40);
                h.view(None);
            }),
        ),
    ];
    for (name, steps) in orders {
        let h = after(|h| {
            h.state_at(&exited(p(), WALL + 30, true), 30);
            steps(h);
        });
        assert_eq!(h.ends(), [EndKind::Dropped], "{name}");
        assert!(h.t.is_open(), "{name}: a new session");
        assert_eq!(
            h.t.traffic(),
            Some(CounterLine::Dash),
            "{name}: a new baseline"
        );
    }
    for step in [UserStep::Disconnect, UserStep::Cancel] {
        for decision_first in [true, false] {
            let h = after(|h| {
                h.state_at(&exited(p(), WALL + 30, true), 30);
                let w = waiting(p(), h.t0);
                if decision_first {
                    h.decision(p(), WALL + 30, w);
                    h.user(step);
                } else {
                    h.user(step);
                    h.decision(p(), WALL + 30, w);
                }
                h.view(None);
            });
            assert_eq!(h.ends(), [EndKind::Dropped], "{step:?}");
            assert!(!h.t.is_open());
        }
    }
    let h = after(|h| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        h.user(UserStep::Connect);
        h.decision(p(), WALL + 30, gave_up(GiveUpReason::AuthFailed));
    });
    assert_eq!(
        h.ends(),
        [EndKind::GaveUp {
            reason: GiveUpKind::AuthFailed
        }]
    );
    // No pending drop: no effect.
    let mut h = H::new();
    for step in [UserStep::Connect, UserStep::Disconnect, UserStep::Cancel] {
        h.user(step);
    }
    assert!(h.writes.is_empty());
}

/// Task 036 T-SB3 (sibling S3): the `Idle` an `ocui status` makes the Helper publish after an
/// `Exited` (its read-once `Status`) changes nothing: in `AwaitDecision` (after a drop) and in
/// `None` (after a never-connected exit), once or twice, no record is written and the pending
/// decision still writes its one record.
#[test]
fn idle_after_exited_changes_nothing() {
    let h = after(|h| {
        h.state_at(&exited(p(), WALL + 30, true), 30);
        h.state_at(&TunnelState::Idle {}, 31);
        h.state_at(&TunnelState::Idle {}, 32);
        assert!(h.writes.is_empty(), "{:?}", h.ends());
        h.decision(p(), WALL + 30, None);
    });
    assert_eq!(h.ends(), [EndKind::Dropped]);
    assert_eq!(h.writes[0].ended_at, SINCE + 130);

    let mut h = H::new();
    h.state(&TunnelState::Connecting { profile_id: p() });
    h.state(&exited(p(), WALL, false));
    h.state(&TunnelState::Idle {});
    h.state(&TunnelState::Idle {});
    assert!(h.writes.is_empty());
    assert_eq!(h.t.next_poll(), None);
}
