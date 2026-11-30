//! The scenario frame: [`run`] checks the Helper is `Idle`, waits until the container answers a
//! fingerprint probe, records the scenario's fresh Profile id in the run-profiles file, opens a
//! `Subscribe` stream, runs the body, then tears down only this scenario's Tunnel
//! ([`crate::teardown`]), on a failed body too. Bodies return `Err(message)` instead of
//! panicking, so the teardown always runs; messages hold kinds and ids, never a secret.
//! The make it gateway never asks for a one-time code (task 018): an `OtpRequested` event or an
//! `AwaitingOtp` state seen by any wait fails the scenario ([`otp_failure`]).

use std::net::IpAddr;
use std::time::Duration;

use ocui_core::credentials::SessionCookie;
use ocui_core::ipc::{ProfileWire, Reply, Request, Secret, SocketPath, TunnelState};
use ocui_core::profile::{
    DnsInput, Fingerprint, Profile, ProfileFields, ProfileId, ProfileInput, RoutingInput,
};
use tokio::io::AsyncWriteExt;
use tokio::time::{Instant, sleep};

use crate::client::{Conn, Events, ItError, STATE_WAIT};
use crate::env::{self, ItEnv};
use crate::fixture::{self, Fixture, USER};
use crate::host;
use crate::teardown::teardown;

/// A scenario's result: `Err` holds the failure message.
pub type Outcome = Result<(), String>;

/// How long [`Ctx::ready`] waits for ocserv to answer a probe.
pub const READY_DEADLINE: Duration = Duration::from_secs(60);
const PROBE_DEADLINE: Duration = Duration::from_secs(40);
/// How long a `CookieIssued` may trail `Connected`.
pub const COOKIE_DEADLINE: Duration = Duration::from_secs(10);

/// `true` when `ip` is a host address of the ocserv pool `10.217.66.0/24` (not `.0`, not `.255`).
#[must_use]
pub fn in_pool(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, d] = v4.octets();
            (a, b, c) == (10, 217, 66) && d != 0 && d != 255
        }
        IpAddr::V6(_) => false,
    }
}

/// `Some(message)` when `reply` is an `OtpRequested` event or a `StateChanged` to `AwaitingOtp`
/// (the fixture gateway has no second factor); `None` for every other reply.
#[must_use]
pub fn otp_failure(reply: &Reply) -> Option<String> {
    match reply {
        Reply::OtpRequested { profile_id, .. } => Some(format!(
            "the gateway asked for a one-time code (Profile {profile_id})"
        )),
        Reply::StateChanged {
            state: state @ TunnelState::AwaitingOtp { .. },
        } => Some(format!("unexpected {state:?}")),
        _ => None,
    }
}

fn fail<T>(what: impl std::fmt::Display) -> Result<T, String> {
    Err(what.to_string())
}

fn it_err(step: &str) -> impl FnOnce(ItError) -> String + '_ {
    move |e| format!("{step}: {e:?}")
}

/// One scenario's state.
pub struct Ctx {
    /// The run's parameters.
    pub env: ItEnv,
    /// The fixture password.
    pub fixture: Fixture,
    /// The command connection.
    pub conn: Conn,
    /// The `Subscribe` stream.
    pub events: Events,
    /// This scenario's Profile id.
    pub id: ProfileId,
    /// The last `CookieIssued` for [`Ctx::id`] the waits saw.
    pub cookie: Option<SessionCookie>,
}

/// The scenarios' Profile values for the container on `port`: password sign-in as the fixture
/// user, `server` routing (the gateway's one pushed route, 10.217.66.0/24, no `extra`) and
/// `server` DNS (openconnect's values untouched; the gateway pushes none), and `pin` when given.
#[must_use]
pub fn profile_input(port: u16, pin: Option<&Fingerprint>) -> ProfileInput {
    ProfileInput {
        name: "ocui-it".into(),
        server_url: format!("https://127.0.0.1:{port}"),
        protocol: None,
        username: USER.into(),
        auth_group: None,
        reconnect_timeout_secs: None,
        server_fingerprint: pin.map(|p| p.as_str().to_owned()),
        auth: Some("password".into()),
        routing: RoutingInput::default(),
        dns: DnsInput::default(),
        kill_switch: false,
        allow_lan: false,
    }
}

impl Ctx {
    /// A Profile for the container with this scenario's id, and `pin` when given.
    ///
    /// # Errors
    /// 001's refusal (not reached: every value is fixed).
    pub fn profile(&self, pin: Option<&Fingerprint>) -> Result<ProfileWire, String> {
        let fields = ProfileFields::parse(&profile_input(self.env.port, pin))
            .map_err(|e| format!("profile: {e:?}"))?;
        Ok(ProfileWire::new(Profile::new(self.id, fields)))
    }

    /// The container's pin (computed inside it).
    ///
    /// # Errors
    /// The host step's message.
    pub async fn server_pin(&self) -> Result<Fingerprint, String> {
        host::server_pin(&self.env.container).await.map_err(|e| e.0)
    }

    /// Sends `request` on the command connection.
    ///
    /// # Errors
    /// The exchange's error kind.
    pub async fn request(&mut self, request: &Request) -> Result<Reply, String> {
        self.conn.request(request).await.map_err(it_err("request"))
    }

    /// Probes until ocserv answers with a pin, within [`READY_DEADLINE`].
    ///
    /// # Errors
    /// The last probe outcome when the deadline passes, or an unexpected reply.
    pub async fn ready(&mut self) -> Result<Fingerprint, String> {
        let until = Instant::now() + READY_DEADLINE;
        let probe = Request::ProbeFingerprint {
            profile: self.profile(None)?,
        };
        loop {
            let reply = self
                .conn
                .request_within(&probe, PROBE_DEADLINE)
                .await
                .map_err(it_err("ProbeFingerprint"))?;
            match reply {
                Reply::Fingerprint { pin } => return Ok(pin),
                Reply::ProbeFailed { .. } if Instant::now() < until => {
                    sleep(Duration::from_secs(1)).await;
                }
                other => return fail(format!("ocserv not ready: {other:?}")),
            }
        }
    }

    /// Sends `Connect` with `secret` and expects `Connecting{id}`.
    ///
    /// # Errors
    /// Any other reply.
    pub async fn connect(&mut self, pin: Option<&Fingerprint>, secret: Secret) -> Outcome {
        let request = Request::Connect {
            profile: self.profile(pin)?,
            secret,
        };
        match self.request(&request).await? {
            Reply::Connecting { profile_id } if profile_id == self.id => Ok(()),
            other => fail(format!("Connect answered {other:?}")),
        }
    }

    /// Reads events until `want` returns `Some(true)` for a `StateChanged` state (returned) or
    /// `Some(false)` (a failure), within [`STATE_WAIT`]. `CookieIssued` for this id is kept in
    /// [`Ctx::cookie`].
    ///
    /// # Errors
    /// A refused state, the deadline, or a stream error.
    pub async fn wait_state(
        &mut self,
        what: &str,
        mut want: impl FnMut(&TunnelState) -> Option<bool>,
    ) -> Result<TunnelState, String> {
        let until = Instant::now() + STATE_WAIT;
        loop {
            let next = self.events.next_until(until).await;
            if let Some(why) = next.as_ref().ok().and_then(otp_failure) {
                return fail(format!("waiting for {what}: {why}"));
            }
            match next {
                Ok(Reply::StateChanged { state }) => match want(&state) {
                    Some(true) => return Ok(state),
                    Some(false) => return fail(format!("waiting for {what}: got {state:?}")),
                    None => {}
                },
                Ok(Reply::CookieIssued { profile_id, cookie }) if profile_id == self.id => {
                    self.cookie = Some(cookie);
                }
                Ok(_) => {}
                Err(e) => return fail(format!("waiting for {what}: {e:?}")),
            }
        }
    }

    /// Waits for `Connected{id}` (an `Exited{id}` fails) and returns its address, which must be in
    /// the pool.
    ///
    /// # Errors
    /// As [`Ctx::wait_state`], or an address outside the pool.
    pub async fn wait_connected(&mut self) -> Result<IpAddr, String> {
        let id = self.id;
        let state = self
            .wait_state("Connected", |s| match s {
                TunnelState::Connected { profile_id, .. } if *profile_id == id => Some(true),
                TunnelState::Exited { profile_id, .. } if *profile_id == id => Some(false),
                _ => None,
            })
            .await?;
        let TunnelState::Connected { ip, .. } = state else {
            return fail("not Connected");
        };
        if in_pool(ip) {
            Ok(ip)
        } else {
            fail("the assigned address is outside 10.217.66.0/24")
        }
    }

    /// `Connect` with the pin and the fixture password, then [`Ctx::wait_connected`].
    ///
    /// # Errors
    /// As [`Ctx::connect`] and [`Ctx::wait_connected`].
    pub async fn connect_password(&mut self, pin: &Fingerprint) -> Result<IpAddr, String> {
        let password = self
            .fixture
            .password()
            .map_err(|e| format!("fixture password: {e:?}"))?;
        self.connect(Some(pin), Secret::Password(password)).await?;
        self.wait_connected().await
    }

    /// The Session cookie issued for this id: the one already seen, or the next `CookieIssued`
    /// within [`COOKIE_DEADLINE`].
    ///
    /// # Errors
    /// None within the deadline.
    pub async fn take_cookie(&mut self) -> Result<SessionCookie, String> {
        if let Some(c) = self.cookie.take() {
            return Ok(c);
        }
        let id = self.id;
        let until = Instant::now() + COOKIE_DEADLINE;
        loop {
            let next = self.events.next_until(until).await;
            if let Some(why) = next.as_ref().ok().and_then(otp_failure) {
                return fail(format!("waiting for CookieIssued: {why}"));
            }
            match next {
                Ok(Reply::CookieIssued { profile_id, cookie }) if profile_id == id => {
                    return Ok(cookie);
                }
                Ok(_) => {}
                Err(e) => return fail(format!("waiting for CookieIssued: {e:?}")),
            }
        }
    }
}

async fn record(env: &ItEnv, id: ProfileId) -> Outcome {
    let mut f = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&env.run_profiles)
        .await
        .map_err(|e| format!("run-profiles: {}", e.kind()))?;
    f.write_all(format!("{id}\n").as_bytes())
        .await
        .map_err(|e| format!("run-profiles: {}", e.kind()))
}

/// Runs one scenario (see the module docs). The result is the body's failure, then the
/// teardown's, joined.
///
/// # Errors
/// The setup, body or teardown failure messages.
pub async fn run(body: impl AsyncFnOnce(&mut Ctx) -> Outcome) -> Outcome {
    let env = env::from_env().map_err(|e| format!("environment: {e:?}"))?;
    let fixture = fixture::load().map_err(|e| format!("fixture: {e:?}"))?;
    let socket = SocketPath::production();
    let mut conn = Conn::open(&socket).await.map_err(it_err("Helper"))?;
    match conn
        .request(&Request::Status {})
        .await
        .map_err(it_err("Status"))?
    {
        Reply::Status {
            state: TunnelState::Idle {},
            ..
        } => {}
        other => {
            return fail(format!(
                "the Helper is not Idle before the scenario: {other:?}"
            ));
        }
    }
    let id = ProfileId::new_v4();
    record(&env, id).await?;
    let events = Events::subscribe(&socket)
        .await
        .map_err(it_err("Subscribe"))?;
    let mut ctx = Ctx {
        env,
        fixture,
        conn,
        events,
        id,
        cookie: None,
    };
    let result = match ctx.ready().await {
        Ok(_) => body(&mut ctx).await,
        Err(e) => Err(e),
    };
    let torn = match Conn::open(&socket).await {
        Ok(mut c) => teardown(&mut c, &[id])
            .await
            .map_err(|e| format!("teardown: {e:?}")),
        Err(e) => fail(format!("teardown: {e:?}")),
    };
    match (result, torn) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(a), Ok(())) => Err(a),
        (Ok(()), Err(b)) => Err(b),
        (Err(a), Err(b)) => Err(format!("{a}; {b}")),
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;

    #[test]
    fn in_pool() {
        let v4 = |d| IpAddr::V4(Ipv4Addr::new(10, 217, 66, d));
        assert!(super::in_pool(v4(2)));
        assert!(super::in_pool(v4(1)));
        assert!(super::in_pool(v4(254)));
        assert!(!super::in_pool(v4(0)));
        assert!(!super::in_pool(v4(255)));
        assert!(!super::in_pool(IpAddr::V4(Ipv4Addr::new(10, 217, 67, 2))));
        assert!(!super::in_pool(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2))));
        assert!(!super::in_pool(IpAddr::V6(Ipv6Addr::LOCALHOST)));
    }

    #[test]
    fn the_profile_is_password_server_routing_server_dns() {
        let fields = ProfileFields::parse(&profile_input(8443, None)).unwrap();
        assert_eq!(fields.auth(), ocui_core::profile::Auth::Password);
        assert_eq!(
            fields.routing().mode(),
            ocui_core::profile::RoutingMode::Server
        );
        assert_eq!(fields.routing().include().len(), 0);
        assert_eq!(fields.routing().extra().len(), 0);
        assert_eq!(fields.dns().mode(), ocui_core::profile::DnsMode::Server);
        assert_eq!(fields.dns().servers().len(), 0);
        assert_eq!(fields.dns().search_domains().len(), 0);
    }

    #[test]
    fn otp_events_fail_the_scenario() {
        let id = ProfileId::new_v4();
        let label = ocui_core::ipc::OtpLabel::from_line(b"Code:").unwrap();
        let fails = [
            Reply::OtpRequested {
                profile_id: id,
                label,
            },
            Reply::StateChanged {
                state: TunnelState::AwaitingOtp { profile_id: id },
            },
        ];
        for r in &fails {
            assert!(otp_failure(r).is_some(), "{r:?}");
        }
        let passes = [
            Reply::StateChanged {
                state: TunnelState::Connecting { profile_id: id },
            },
            Reply::StateChanged {
                state: TunnelState::Idle {},
            },
            Reply::Kicked {},
        ];
        for r in &passes {
            assert!(otp_failure(r).is_none(), "{r:?}");
        }
    }
}
