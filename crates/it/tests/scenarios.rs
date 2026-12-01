//! The ten `make it` scenarios (task 016 §2; task 031.02: the last two), against the installed Helper and the ocserv
//! container `scripts/it.sh` started (`OCUI_IT_*`). Run one at a time (`--test-threads=1`);
//! each is self-contained through `scenario::run` (Idle before, own Tunnel torn down after).

use ocui_core::ipc::{ExitReason, Reply, Request, Secret, SuspendHow, Teardown, TunnelState};
use ocui_core::profile::Fingerprint;
use ocui_it::host;
use ocui_it::scenario::{Ctx, Outcome, run};
use tokio::time::{Duration, Instant};

fn check(outcome: Outcome) {
    if let Err(e) = outcome {
        panic!("{e}");
    }
}

fn wrong_pin() -> Fingerprint {
    // pin-sha256 of 32 zero bytes: valid by 001's rule, never a real server's pin.
    Fingerprint::try_from(format!("pin-sha256:{}=", "A".repeat(43)).as_str()).unwrap()
}

async fn route_default() -> Result<host::Route, String> {
    host::default_route().await.map_err(|e| e.0)
}

async fn expect(
    ctx: &mut Ctx,
    request: &Request,
    what: &str,
    ok: impl Fn(&Reply) -> bool,
) -> Outcome {
    let reply = ctx.request(request).await?;
    if ok(&reply) {
        Ok(())
    } else {
        Err(format!("{what}: got {reply:?}"))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn probe_then_pin() {
    check(
        run(async |ctx| {
            let real = ctx.server_pin().await?;
            let probe = Request::ProbeFingerprint {
                profile: ctx.profile(None)?,
            };
            expect(
                ctx,
                &probe,
                "ProbeFingerprint",
                |r| matches!(r, Reply::Fingerprint { pin } if *pin == real),
            )
            .await
        })
        .await,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn connect_with_password() {
    check(
        run(async |ctx| {
            let pin = ctx.server_pin().await?;
            let before = route_default().await?;
            ctx.connect_password(&pin).await?;
            ctx.take_cookie().await?;
            let during = route_default().await?;
            if during != before {
                return Err(format!(
                    "the default route changed: {before:?} → {during:?}"
                ));
            }
            Ok(())
        })
        .await,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn disconnect_clean() {
    check(
        run(async |ctx| {
            let pin = ctx.server_pin().await?;
            let before = host::utun_interfaces().await.map_err(|e| e.0)?;
            ctx.connect_password(&pin).await?;
            let during = host::utun_interfaces().await.map_err(|e| e.0)?;
            let new: Vec<_> = during.difference(&before).cloned().collect();
            let [utun] = new.as_slice() else {
                return Err(format!("expected exactly one new utun, got {new:?}"));
            };
            expect(ctx, &Request::Disconnect {}, "Disconnect", |r| {
                matches!(
                    r,
                    Reply::Disconnected {
                        how: Teardown::Clean
                    }
                )
            })
            .await?;
            let after = host::utun_interfaces().await.map_err(|e| e.0)?;
            if after.contains(utun) {
                return Err(format!("{utun} is still there after Disconnect"));
            }
            expect(ctx, &Request::Status {}, "Status", |r| {
                matches!(
                    r,
                    Reply::Status {
                        state: TunnelState::Idle {},
                        ..
                    }
                )
            })
            .await?;
            let lo = host::route("127.0.0.1").await.map_err(|e| e.0)?;
            if lo.interface != "lo0" {
                return Err(format!(
                    "127.0.0.1 routes through {} after Disconnect",
                    lo.interface
                ));
            }
            Ok(())
        })
        .await,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnect_with_cookie() {
    check(
        run(async |ctx| {
            let pin = ctx.server_pin().await?;
            ctx.connect_password(&pin).await?;
            let cookie = ctx.take_cookie().await?;
            host::kill_openconnect(&ctx.env.kill)
                .await
                .map_err(|e| e.0)?;
            let id = ctx.id;
            ctx.wait_state("Exited after the kill", |s| match s {
                TunnelState::Exited {
                    profile_id,
                    was_connected,
                    ..
                } if *profile_id == id => Some(*was_connected),
                _ => None,
            })
            .await?;
            ctx.connect(Some(&pin), Secret::Cookie(cookie)).await?;
            ctx.wait_connected().await?;
            Ok(())
        })
        .await,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn cookie_rejected_then_password() {
    check(
        run(async |ctx| {
            let pin = ctx.server_pin().await?;
            ctx.connect_password(&pin).await?;
            let cookie = ctx.take_cookie().await?;
            expect(ctx, &Request::Disconnect {}, "Disconnect", |r| {
                matches!(r, Reply::Disconnected { .. })
            })
            .await?;
            host::docker_restart(&ctx.env.container)
                .await
                .map_err(|e| e.0)?;
            ctx.ready().await?;
            ctx.connect(Some(&pin), Secret::Cookie(cookie)).await?;
            let id = ctx.id;
            ctx.wait_state("Exited{CookieRejected}", |s| match s {
                TunnelState::Exited {
                    profile_id, reason, ..
                } if *profile_id == id => Some(*reason == ExitReason::CookieRejected),
                TunnelState::Connected { profile_id, .. } if *profile_id == id => Some(false),
                _ => None,
            })
            .await?;
            ctx.connect_password(&pin).await?;
            Ok(())
        })
        .await,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_password() {
    check(
        run(async |ctx| {
            let pin = ctx.server_pin().await?;
            let wrong = ctx.fixture.wrong_password().map_err(|e| format!("{e:?}"))?;
            ctx.connect(Some(&pin), Secret::Password(wrong)).await?;
            let id = ctx.id;
            ctx.wait_state("Exited{AuthFailed}", |s| match s {
                TunnelState::Exited {
                    profile_id,
                    reason,
                    was_connected,
                    ..
                } if *profile_id == id => Some(*reason == ExitReason::AuthFailed && !was_connected),
                TunnelState::Connected { profile_id, .. } if *profile_id == id => Some(false),
                _ => None,
            })
            .await?;
            Ok(())
        })
        .await,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pin_mismatch() {
    check(
        run(async |ctx| {
            let real = ctx.server_pin().await?;
            let password = ctx.fixture.password().map_err(|e| format!("{e:?}"))?;
            ctx.connect(Some(&wrong_pin()), Secret::Password(password))
                .await?;
            let id = ctx.id;
            ctx.wait_state("Exited{CertMismatch}", |s| match s {
                TunnelState::Exited {
                    profile_id, reason, ..
                } if *profile_id == id => {
                    Some(matches!(reason, ExitReason::CertMismatch { pin } if *pin == real))
                }
                TunnelState::Connected { profile_id, .. } if *profile_id == id => Some(false),
                _ => None,
            })
            .await?;
            Ok(())
        })
        .await,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn suspend_and_kick() {
    check(
        run(async |ctx| {
            let pin = ctx.server_pin().await?;
            let before = route_default().await?;
            ctx.connect_password(&pin).await?;
            let cookie = ctx.take_cookie().await?;
            expect(ctx, &Request::Suspend {}, "Suspend", |r| {
                matches!(r, Reply::Suspended { how: SuspendHow::Hangup })
            })
            .await?;
            let id = ctx.id;
            ctx.wait_state("Suspended", |s| match s {
                TunnelState::Suspended { profile_id, .. } if *profile_id == id => Some(true),
                TunnelState::Exited { .. } => Some(false),
                _ => None,
            })
            .await?;
            ctx.connect(Some(&pin), Secret::Cookie(cookie)).await?;
            ctx.wait_connected().await?;
            if route_default().await? != before {
                return Err("the default route changed after the cookie Connect".into());
            }
            expect(ctx, &Request::Kick {}, "Kick", |r| matches!(r, Reply::Kicked {})).await?;
            // A fixed 15 s window (plan fix F4): no ending state; Connecting / Connected of this id
            // are allowed (openconnect may or may not print a new `Configured as` line).
            let until = Instant::now() + Duration::from_secs(15);
            loop {
                match ctx.events.next_until(until).await {
                    Ok(Reply::StateChanged { state }) => match state {
                        TunnelState::Connecting { profile_id } | TunnelState::Connected { profile_id, .. }
                            if profile_id == id => {}
                        other => return Err(format!("after Kick: {other:?}")),
                    },
                    Ok(Reply::OtpRequested { .. }) => {
                        return Err("after Kick: the gateway asked for a one-time code".into());
                    }
                    Ok(_) => {}
                    Err(ocui_it::client::ItError::TimedOut) => break,
                    Err(e) => return Err(format!("after Kick: {e:?}")),
                }
            }
            expect(ctx, &Request::Status {}, "Status after Kick", |r| {
                matches!(r, Reply::Status { state: TunnelState::Connected { profile_id, .. }, .. } if *profile_id == id)
            })
            .await?;
            if route_default().await? != before {
                return Err("the default route changed after Kick".into());
            }
            Ok(())
        })
        .await,
    );
}

/// A gnutls system priority file that disables TLS 1.2 and 1.3: read, no session with ocserv
/// comes up.
const WEAK_CONFIG: &str = "[overrides]\ndisabled-version = tls1.2\ndisabled-version = tls1.3\n";

/// T15 (task 031.02, AC3, §8b shapes 1-2, §11): with ocserv's certificate planted as Homebrew's
/// CA file and a TLS-disabling Homebrew gnutls config, a pinned password connect still comes up
/// (the config is not read; before 031.02 it failed) and a pinless cookie `Connect` exits
/// without a Tunnel (the planted CA is not trusted; before 031.02 it connected). The plants are
/// removed afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn planted_brew_tls_files_change_nothing() {
    check(
        run(async |ctx| {
            let pin = ctx.server_pin().await?;
            let cert = host::server_cert(&ctx.env.container)
                .await
                .map_err(|e| e.0)?;
            let mut brew = host::BrewGnutls::find().map_err(|e| e.0)?;
            brew.plant("cert.pem", cert.as_bytes()).map_err(|e| e.0)?;
            brew.plant("config", WEAK_CONFIG.as_bytes())
                .map_err(|e| e.0)?;
            ctx.connect_password(&pin).await?;
            let cookie = ctx.take_cookie().await?;
            expect(ctx, &Request::Disconnect {}, "Disconnect", |r| {
                matches!(r, Reply::Disconnected { .. })
            })
            .await?;
            ctx.connect(None, Secret::Cookie(cookie)).await?;
            let id = ctx.id;
            ctx.wait_state("Exited (pinless, planted CA)", |s| match s {
                TunnelState::Exited { profile_id, .. } if *profile_id == id => Some(true),
                TunnelState::Connected { profile_id, .. } if *profile_id == id => Some(false),
                _ => None,
            })
            .await?;
            drop(brew);
            Ok(())
        })
        .await,
    );
}

/// T16 (task 031.02, AC4): with Homebrew's `etc/gnutls` hidden, a fingerprint probe through the
/// Helper returns the container's pin and a pinned password connect comes up; restored after.
#[tokio::test(flavor = "multi_thread")]
async fn brew_gnutls_hidden_still_connects() {
    check(
        run(async |ctx| {
            let real = ctx.server_pin().await?;
            let mut brew = host::BrewGnutls::find().map_err(|e| e.0)?;
            brew.hide().map_err(|e| e.0)?;
            let probed = ctx.ready().await?;
            if probed != real {
                return Err(format!("the probe returned {probed:?}, not {real:?}"));
            }
            ctx.connect_password(&real).await?;
            drop(brew);
            Ok(())
        })
        .await,
    );
}
