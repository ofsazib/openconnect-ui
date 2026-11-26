//! Task 014: `Suspend` and `Kick` through the Tunnel actor against the real `fake-openconnect`
//! (`014-log-plan.md`, Test Table AC1, AC4, AC9, §8b G1).

use ocui_core::ipc::SuspendHow;

use super::*;

const UP: &[u8] = b"Configured as 10.0.0.1, with SSL connected and DTLS in progress\n";

/// A cookie run whose fake printed its address; returns the fake's pid once the actor reports
/// `Connected`.
async fn connected(h: &H) -> u32 {
    h.fake.set_output(UP, b"");
    let pid = h.running_cookie().await;
    let end = Instant::now() + FAKE_WAIT;
    while !matches!(h.status().await, TunnelState::Connected { .. }) {
        assert!(Instant::now() < end, "never connected");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    pid
}

fn is_suspended(state: &TunnelState) -> bool {
    matches!(state, TunnelState::Suspended { profile_id, .. } if *profile_id == id())
}

/// AC1: each fake shape and its answer: exits on SIGHUP → `Hangup`; ignores it → SIGTERM
/// (`Terminated`); ignores SIGHUP and SIGTERM → `Killed`. The state is `Suspended` and `Status`
/// keeps it.
#[tokio::test]
async fn suspend_ends_by_stage() {
    let cases: [(&[&str], SuspendHow, &str); 3] = [
        (&["output", "hup"], SuspendHow::Hangup, "HUP\n"),
        (
            &["output", "ignore-hup", "slow-term"],
            SuspendHow::Terminated,
            "HUP\nTERM\n",
        ),
        (
            &["output", "ignore-hup", "ignore-int-term"],
            SuspendHow::Killed,
            "HUP\nTERM\n",
        ),
    ];
    for (modes, how, signals) in cases {
        let logs = capture_logs();
        let h = start(modes, FAST);
        let pid = connected(&h).await;
        assert_eq!(
            h.call(TunnelCommand::Suspend).await,
            Reply::Suspended { how },
            "{modes:?}"
        );
        assert_eq!(h.fake.record(pid).signals, signals, "{modes:?}");
        for _ in 0..2 {
            assert!(is_suspended(&h.status().await), "{modes:?}");
        }
        // Nothing in the log names the cookie or the address.
        let text = logs.text();
        assert!(
            !text.contains("PLANTED") && !text.contains("10.0.0.1"),
            "{text}"
        );
        h.finish().await;
    }
}

/// AC8: `Suspend` and `Kick` with no Tunnel → `NotConnected`, nothing spawned.
#[tokio::test]
async fn suspend_and_kick_while_idle_are_refused() {
    let h = start(&["hup"], FAST);
    for cmd in [TunnelCommand::Suspend, TunnelCommand::Kick] {
        assert_eq!(
            h.call(cmd).await,
            Reply::Refused {
                error: TunnelError::NotConnected
            }
        );
    }
    assert_eq!(h.fake.spawned(), Vec::<u32>::new());
    h.finish().await;
}

/// AC4 / §8b G1d: `Kick` sends SIGUSR2 to the child; 100 more within the next second are `Busy`
/// and send nothing.
#[tokio::test]
async fn kick_sends_sigusr2_once_per_interval() {
    let h = start(&["output", "usr2"], FAST);
    let pid = connected(&h).await;
    assert_eq!(h.call(TunnelCommand::Kick).await, Reply::Kicked {});
    let t0 = Instant::now();
    let mut busy = 0;
    for _ in 0..100 {
        if h.call(TunnelCommand::Kick).await
            == (Reply::Refused {
                error: TunnelError::Busy,
            })
        {
            busy += 1;
        }
    }
    assert!(
        t0.elapsed() < Duration::from_secs(2),
        "the loop ran past the window"
    );
    assert_eq!(busy, 100);
    let end = Instant::now() + FAKE_WAIT;
    while h.fake.record(pid).signals != "USR2\n" {
        assert!(Instant::now() < end, "{:?}", h.fake.record(pid).signals);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(matches!(h.status().await, TunnelState::Connected { .. }));
    h.finish().await;
}

/// AC9: a child reaped while its exit waits for the drains (still `Running` with an address):
/// `Kick` sends nothing and is refused `NotConnected`.
#[tokio::test]
async fn kick_after_reap_sends_nothing() {
    let logs = capture_logs();
    let fake = FakeDir::new(&["output", "orphan", "exit=0"]);
    fake.set_output(UP, b"");
    let mut cfg = config_for(&fake, FAST);
    cfg.drain_grace = Duration::from_secs(30);
    let (tunnel, _actor) = spawn(cfg);
    let h = H { fake, tunnel };
    let pid = h.running_cookie().await;
    let end = Instant::now() + FAKE_WAIT;
    while !logs.text().contains("tunnel_exited") {
        assert!(Instant::now() < end, "never reaped");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(matches!(h.status().await, TunnelState::Connected { .. }));
    assert_eq!(
        h.call(TunnelCommand::Kick).await,
        Reply::Refused {
            error: TunnelError::NotConnected
        }
    );
    assert!(logs.text().contains("signal_skipped"), "{}", logs.text());
    assert!(!logs.text().contains("kick_signal"), "{}", logs.text());
    let orphan = h.fake.orphan_pid(pid).unwrap();
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(i32::try_from(orphan).unwrap()),
        nix::sys::signal::Signal::SIGKILL,
    )
    .unwrap();
    h.finish().await;
}

/// §8 user Disconnect during sleep handling: a Disconnect joining a suspend at SIGHUP sends
/// SIGINT; the Suspend is refused and the state ends `Idle`.
#[tokio::test]
async fn disconnect_joining_a_suspend_ends_idle() {
    let h = start(&["output", "ignore-hup"], FAST);
    let pid = connected(&h).await;
    let tunnel = h.tunnel.clone();
    let suspend = tokio::spawn(async move { tunnel.call(TunnelCommand::Suspend).await });
    let end = Instant::now() + FAKE_WAIT;
    while h.fake.record(pid).signals != "HUP\n" {
        assert!(Instant::now() < end, "no HUP");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        h.disconnect().await,
        Reply::Disconnected {
            how: Teardown::Clean
        }
    );
    assert_eq!(
        suspend.await.unwrap(),
        Some(Reply::Refused {
            error: TunnelError::NotConnected
        })
    );
    assert_eq!(h.status().await, TunnelState::Idle {});
    h.finish().await;
}
