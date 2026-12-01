//! The Reconnect policy driver (task 010): one tokio task that owns the pure
//! `ocui_core::reconnect::Policy`, feeds it the controller's [`DriverMsg`]s and its own timer,
//! runs its effects and sends its view to the main thread as [`UiMsg::Reconnect`].
//!
//! The main thread only sends [`DriverMsg`]s over an unbounded channel (never awaits the
//! driver). The timer is [`Clock::sleep_until`] of `Policy::deadline` (async; the app's clock
//! is [`SystemClock`]). Each `Attempt` effect spawns one [`attempt_task`] with its own cancel
//! flag; a `CancelAttempt` sets that flag. `DriverMsg::Profiles` (sent after each Settings job,
//! task 011) replaces the driver's Profile list: the next attempt connects the Profile as saved;
//! when the list no longer holds the Profile the policy is `Waiting` / `Attempting` for, the
//! driver feeds `Input::ProfileGone` (→ `Idle`, no marker, a running attempt cancelled); any
//! other list change runs no policy step.
//!
//! After the step of the first state since start (`DriverMsg::State { first: true }`), the
//! driver sends [`UiMsg::FirstStateTaken`] once, after that step's [`UiMsg::Reconnect`]:
//! `policy_active` is `true` while the policy has a run for a Profile (`Waiting`, `Attempting`,
//! and task 014's `Suspended`, `Resuming`, `Offline`) and `false` for `Idle` and `GaveUp`
//! (task 022: the launch rule connects only when it is `false`).
//!
//! The cancelled-drop marker (review r1 F1): before its first message the driver loads the
//! marker from `marker_dir` in `spawn_blocking` and builds the policy with it; a
//! `RememberCancel` effect writes it there in `spawn_blocking`, awaited before the driver takes
//! its next message. Load outcomes (closed table; none stops the driver):
//!
//! | [`marker_file::load`] result | policy built with |
//! | --- | --- |
//! | `Ok(Some(drop))` | that drop |
//! | `Ok(None)` (no file), or no `marker_dir` | no marker |
//! | `Err(_)` (unreadable, not a regular file, too large, malformed, other version), or the blocking task failed | no marker; one `reconnect_marker_unreadable` warning with the error kind |
//!
//! A failed write logs `reconnect_marker_save_failed` with the error kind; the policy still
//! holds the Cancel for this run.
//!
//! Notices (task 015): the driver owns one `ocui_core::notify::Watch`. After each policy step
//! (and its effects) it gives the watch the step's input and the policy state before and after
//! it (tables R and W of `ocui_core::notify`); an event is rendered with the Profile's name from
//! the driver's Profile list (replaced by each `DriverMsg::Profiles`) and sent as
//! [`UiMsg::Notice`] before the view of the same turn (`notice_emitted`, info); an event for a
//! Profile not in the list is dropped (`notice_skipped`, debug). `DriverMsg::UserConnectEnded`
//! disarms the watch and runs no policy step. A closed `UiSink` ends the driver.
//!
//! Task 013: the driver converts the Profile into a `PinnedProfile` before it spawns
//! [`attempt_task`]; a Profile without a stored pin gets `NoFingerprint` with no task, no Keychain
//! read and no Helper connection (the policy gives up). `attempt_task` builds its frame with
//! `connect::connect_frame`.
//!
//! [`attempt_task`]: reads the secret in `spawn_blocking` — `Auth::CookieFirst` asks
//! `next_auth` (a stored Session cookie → `Secret::Cookie`, else the password);
//! `Auth::Password` reads only the password — then builds and encodes the whole
//! `Connect { profile, secret }` frame, checks the cancel flag, and only then opens the Helper connection.
//! Outcomes (closed table):
//!
//! | step result | outcome |
//! | --- | --- |
//! | password `get` → `NotFound` | `NoPassword`, no Helper connection |
//! | password `get` → `Locked` / `AccessDenied` | `KeychainLocked` / `KeychainDenied`, no Helper connection |
//! | password `get` → `InvalidInput` / `InvalidCookie` / `Other`, or a blocking read failed | `Failed(KeychainError)`, no Helper connection |
//! | encode error | `Failed(Unreachable)`, no Helper connection |
//! | cancel flag set | no outcome, no Helper connection |
//! | reply `Connecting` | `Sent` |
//! | reply `Refused{AlreadyConnected}` | `AlreadyConnected` |
//! | reply `Refused{OpenconnectUnavailable}` / `Refused{SpawnFailed}` | `Failed(OpenconnectUnavailable / SpawnFailed)` |
//! | reply `Refused{Busy}` (a fingerprint probe runs; task 013) | `Failed(Unreachable)`: counted, retried after the next delay |
//! | any other reply, any `ClientError` | `Failed(Unreachable)` |
//!
//! Its outcome goes back to the driver through an [`AttemptResult`]: dropping it unsent (the
//! task panicked or was dropped) sends `Failed(TaskEnded)`. An attempt doesn't send the cookie
//! keeper's `UserConnect`. Log lines carry the attempt number and kinds only.
//!
//! An SSO Profile (task 020; `auth = sso`) never reads its password and never starts a browser
//! (the driver has no sign-in launcher). Its secret, by this closed table:
//!
//! | auth / step result | outcome |
//! | --- | --- |
//! | `CookieFirst`, `get_cookie` → `Ok` | `Secret::Cookie` |
//! | `CookieFirst`, `get_cookie` → `NotFound` / `InvalidCookie` | `SignInNeeded`, no Helper connection |
//! | `CookieFirst`, `get_cookie` → `Locked` / `AccessDenied` | `KeychainLocked` / `KeychainDenied`, no Helper connection |
//! | `CookieFirst`, `get_cookie` → `InvalidInput` / `InvalidTotp` / `Other`, or a blocking read failed | `Failed(KeychainError)`, no Helper connection |
//! | `Password` (after `CookieRejected`) | `SignInNeeded`, no Keychain call, no Helper connection |
//!
//! Connection history (task 027): after each turn whose message is a `State(Exited { profile_id,
//! at, was_connected: true, .. })`, the driver sends [`UiMsg::DropDecision`] with that drop and
//! the policy's view after the turn, behind that turn's [`UiMsg::Reconnect`] in the sink's order.
//! User steps arrive as [`DriverMsg::User`], built only by [`UserStepMsg::record`].
//!
//! Sleep, wake and network (task 014). The driver keeps the last Tunnel state and a
//! `netwatch::Debounce`; its timer is the earlier of the policy's deadline and the debounce
//! window. Messages (closed table):
//!
//! | message | driver action |
//! | --- | --- |
//! | `WillSleep` | policy `Sleep`; with the last state `Connected` / `Connecting`, spawns [`suspend_task`] (the driver goes on at once) |
//! | `DidWake` | `TrustWatch::on_wake` (task 023), then policy `Wake` |
//! | `WifiChanged` (task 023) | `TrustWatch::on_changed` |
//! | `TrustSettings(s)` (task 023) | `TrustWatch::on_settings`; a read when the list went from empty to non-empty |
//! | `Path(sample)` | `Debounce::sample`; an event goes through the rows below |
//! | timer | a read when `TrustWatch::poll` is due (task 023); `Debounce::poll`; policy `Tick` (after the turn's trust input, before its network input) |
//! | event `Changed` / `Back` | a read first (task 023); policy `NetworkChanged` / `NetworkBack`; with the last state `Connected`, spawns [`kick_task`] |
//! | event `Lost` | `TrustWatch::on_lost` first (task 023); policy `NetworkLost` |
//!
//! [`suspend_task`] sends `Suspend` and waits at most `suspend_wait` ([`SUSPEND_WAIT`]):
//! `Suspended` → `suspend_done` (info); `Refused` → `suspend_refused` (info); no reply in time →
//! `suspend_reply_timeout` (warn); a client error or another reply → `suspend_failed` (warn).
//! [`kick_task`] sends `Kick`: `Kicked` → `kick_done`; `Refused { Busy }` → `kick_busy`
//! (debug); another refusal → `kick_refused`; an error → `kick_failed` (warn). Neither retries.
//!
//! Trusted networks (task 023): the driver owns one `ocui_core::trust::TrustWatch`. A read is
//! `WifiInfo::read` in `spawn_blocking`, awaited at most [`WIFI_READ_TIMEOUT`] (2 s), one at a
//! time; a timeout, a failed task or a read asked while one is in flight is a failed read
//! (`wifi_read_failed`, warn, with its kind), which keeps the verdict. The first read runs after
//! the marker load, before the first message. Each report goes to the main thread as
//! `UiMsg::TrustedNetwork` before the turn's `UiMsg::Reconnect`, and its `on` to the policy as
//! `Input::TrustedNetwork` when it changed, before any network input of the same turn. Log lines
//! carry `trusted`, the authorization kind and `disconnect`, never a Wi-Fi name.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::runtime::link::HelperEndpoint;
use ocui_core::credentials::{CredentialError, CredentialStore, NextAuth, next_auth};
use ocui_core::history::{Tracker, TrackerEffect, UserStep};
use ocui_core::ipc::{Reply, Request, Secret, TunnelError, TunnelState, WirePassword};
use ocui_core::netwatch::{Debounce, NetEvent, PathSample};
use ocui_core::notify::{Event, Notice, Watch};
use ocui_core::profile::{Auth as ProfileAuth, PinnedProfile, Profile, ProfileId};
use ocui_core::reconnect::{
    AttemptId, AttemptOutcome, Auth, CancelledDrop, Effect, Factor, FailKind, Input, Policy,
    RandomSource, ReconnectView, State,
};
use ocui_core::settings::AppSettings;
use ocui_core::trust::{TrustReport, TrustWatch, WifiInfo, WifiReading};
use tokio::sync::mpsc;
use tracing::instrument::WithSubscriber as _;

use super::connect::connect_frame;
use super::helper_client::{self, ClientError};
use super::marker_file;
use super::{UiMsg, UiSink, spawn_blocking_traced};

/// The driver's clock: monotonic time, wall time and an async timer.
pub trait Clock: Send + Sync + 'static {
    /// The monotonic now.
    fn now(&self) -> Instant;
    /// The wall time in seconds since the Unix epoch (0 before it).
    fn wall(&self) -> u64;
    /// Waits until `at` (monotonic).
    fn sleep_until(&self, at: Instant) -> impl Future<Output = ()> + Send;
}

/// The app's clock: `Instant::now`, `SystemTime::now` and `tokio::time::sleep_until`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn wall(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }

    fn sleep_until(&self, at: Instant) -> impl Future<Output = ()> + Send {
        tokio::time::sleep_until(at.into())
    }
}

/// The app's jitter source: std's `RandomState` (random keys per process) hashing a counter.
/// Not a cryptographic source; every value maps into [0.8, 1.2] through `Factor::from_random`.
#[derive(Debug, Clone)]
pub struct StdRandom {
    keys: RandomState,
    counter: u64,
}

impl StdRandom {
    /// A source with fresh random keys.
    #[must_use]
    pub fn new() -> Self {
        Self {
            keys: RandomState::new(),
            counter: 0,
        }
    }
}

impl Default for StdRandom {
    fn default() -> Self {
        Self::new()
    }
}

impl RandomSource for StdRandom {
    fn factor(&mut self) -> Factor {
        let mut h = self.keys.build_hasher();
        h.write_u64(self.counter);
        self.counter = self.counter.wrapping_add(1);
        // reason: the low 32 bits of the hash are the random value.
        #[allow(clippy::cast_possible_truncation)]
        Factor::from_random(h.finish() as u32)
    }
}

/// A message to the driver (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriverMsg {
    /// The `Subscribe` stream reported this state; `first` for the first since start.
    State {
        /// The state.
        state: TunnelState,
        /// The first state since the Agent started.
        first: bool,
    },
    /// A user Connect, Disconnect or `Cancel reconnect` (task 027: built only by
    /// [`UserStepMsg::record`], which feeds the `Tracker` passed to it first).
    User(UserStepMsg),
    /// The app is quitting.
    Quit,
    /// The user cancelled the code dialog (task 018).
    OtpCancelled,
    /// The Profile store changed (a Settings job ended, task 011): later attempts connect
    /// these Profiles; a Profile no longer listed is unknown from now on, and the policy ends
    /// when it was for that Profile (module docs).
    Profiles(Vec<Profile>),
    /// The Mac is about to sleep (task 014, from `SystemSink`).
    WillSleep,
    /// The Mac woke (task 014, from `SystemSink`).
    DidWake,
    /// A reading of the network path (task 014, from `SystemSink`).
    Path(PathSample),
    /// A user Connect ended without starting a Tunnel (its click's outcome was not `Sent`;
    /// task 015, sent by the controller): the notification rule forgets it.
    UserConnectEnded,
    /// The Wi-Fi name or the Location authorization changed (task 023, from `SystemSink`).
    WifiChanged,
    /// The trusted networks or `disconnect_on_trusted` changed (task 023, sent by the
    /// controller).
    TrustSettings(Box<AppSettings>),
    /// An attempt ended (sent by attempt tasks only).
    Outcome {
        /// The attempt.
        id: AttemptId,
        /// How it ended.
        outcome: AttemptOutcome,
    },
}

/// A user step for the driver (task 027). Its field is private: [`UserStepMsg::record`] is its
/// only constructor, and it feeds the `Tracker` passed to it the step before it returns the
/// message; the controller passes its own tracker.
///
/// ```
/// use agent::runtime::reconnect::UserStepMsg;
/// use ocui_core::history::{Tracker, UserStep};
/// let mut tracker = Tracker::new();
/// let (msg, effects) = UserStepMsg::record(UserStep::Connect, &mut tracker);
/// assert_eq!(msg.step(), UserStep::Connect);
/// assert!(effects.is_empty());
/// ```
///
/// ```compile_fail
/// use agent::runtime::reconnect::UserStepMsg;
/// use ocui_core::history::UserStep;
/// let msg = UserStepMsg { step: UserStep::Connect };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserStepMsg {
    step: UserStep,
}

impl UserStepMsg {
    /// Feeds `tracker` the step, then returns the driver's message and the tracker's effects.
    #[must_use]
    pub fn record(step: UserStep, tracker: &mut Tracker) -> (Self, Vec<TrackerEffect>) {
        let effects = tracker.on_user(step);
        (Self { step }, effects)
    }

    /// The step.
    #[must_use]
    pub const fn step(&self) -> UserStep {
        self.step
    }
}

/// The driver's sending side.
pub type DriverSender = mpsc::UnboundedSender<DriverMsg>;

/// What [`reconnect_driver`] needs.
pub struct DriverDeps<C: Clock> {
    /// The Helper endpoint.
    pub helper: HelperEndpoint,
    /// The Profiles an attempt can connect.
    pub profiles: Vec<Profile>,
    /// The credential store (cookie and password reads).
    pub store: Arc<dyn CredentialStore>,
    /// Where the view goes.
    pub sink: Arc<dyn UiSink>,
    /// The clock and timer.
    pub clock: C,
    /// The jitter source.
    pub random: Box<dyn RandomSource>,
    /// The cancelled-drop marker's directory (the Profile store's directory in the app);
    /// `None`: no marker is read or written, a Cancel holds for this run only.
    pub marker_dir: Option<PathBuf>,
    /// How long a `Suspend` task waits for the Helper's reply ([`SUSPEND_WAIT`] in the app).
    pub suspend_wait: Duration,
    /// The Wi-Fi port (task 023; `MacWifiInfo` in the app, a fake in tests).
    pub wifi: Arc<dyn WifiInfo>,
    /// How long a Wi-Fi read may take ([`WIFI_READ_TIMEOUT`] in the app).
    pub wifi_timeout: Duration,
    /// The settings read at start: the trusted networks and `disconnect_on_trusted` (task 023).
    pub trust_settings: AppSettings,
}

/// How long a Wi-Fi read may take (task 023).
pub const WIFI_READ_TIMEOUT: Duration = Duration::from_secs(2);

// The launch rule waits for the start report longer than one read may take (plan PF4).
const _: () =
    assert!(ocui_core::launch::LAUNCH_TRUST_WAIT.as_millis() > WIFI_READ_TIMEOUT.as_millis());

/// Why a Wi-Fi read gave no reading (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFailure {
    /// It took longer than the timeout.
    Timeout,
    /// The blocking task failed (it panicked).
    TaskFailed,
    /// A read of this reader was still running.
    InFlight,
}

impl ReadFailure {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::TaskFailed => "task_failed",
            Self::InFlight => "in_flight",
        }
    }
}

/// Clears the in-flight flag when the blocking read ends (returns or panics).
struct InFlightGuard(Arc<AtomicBool>);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Reads [`WifiInfo`] on the blocking pool, one read at a time, with a timeout (task 023).
#[derive(Clone)]
pub struct WifiReader {
    info: Arc<dyn WifiInfo>,
    busy: Arc<AtomicBool>,
    timeout: Duration,
}

impl std::fmt::Debug for WifiReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WifiReader")
    }
}

impl WifiReader {
    /// A reader of `info` with its own in-flight flag.
    #[must_use]
    pub fn new(info: Arc<dyn WifiInfo>, timeout: Duration) -> Self {
        Self {
            info,
            busy: Arc::new(AtomicBool::new(false)),
            timeout,
        }
    }

    /// One read (`want_ssid`: ask for the name) on the blocking pool.
    ///
    /// # Errors
    ///
    /// [`ReadFailure`]: a read still running, a timeout, or a failed task.
    pub async fn read(&self, want_ssid: bool) -> Result<WifiReading, ReadFailure> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(ReadFailure::InFlight);
        }
        let guard = InFlightGuard(Arc::clone(&self.busy));
        let info = Arc::clone(&self.info);
        let task = spawn_blocking_traced(move || {
            let _guard = guard;
            info.read(want_ssid)
        });
        match tokio::time::timeout(self.timeout, task).await {
            Err(_) => Err(ReadFailure::Timeout),
            Ok(Err(_)) => Err(ReadFailure::TaskFailed),
            Ok(Ok(reading)) => Ok(reading),
        }
    }
}

/// How long the will-sleep `Suspend` waits for the Helper's reply (task 014).
pub const SUSPEND_WAIT: Duration = Duration::from_secs(10);

/// Loads the marker (outcomes in the module docs' table).
pub async fn load_marker(dir: Option<PathBuf>) -> Option<CancelledDrop> {
    let dir = dir?;
    match spawn_blocking_traced(move || marker_file::load(&dir)).await {
        Ok(Ok(found)) => found,
        Ok(Err(e)) => {
            tracing::warn!(event = "reconnect_marker_unreadable", error = ?e);
            None
        }
        Err(_) => {
            tracing::warn!(event = "reconnect_marker_unreadable", error = "task_failed");
            None
        }
    }
}

/// Writes `marked` as the marker; a failure is logged (module docs).
pub async fn save_marker(dir: Option<PathBuf>, marked: CancelledDrop) {
    let Some(dir) = dir else {
        return;
    };
    match spawn_blocking_traced(move || marker_file::save(&dir, marked)).await {
        Ok(Ok(())) => tracing::info!(event = "reconnect_marker_saved"),
        Ok(Err(e)) => tracing::warn!(event = "reconnect_marker_save_failed", error = ?e),
        Err(_) => tracing::warn!(
            event = "reconnect_marker_save_failed",
            error = "task_failed"
        ),
    }
}

/// The Profile a `Waiting` / `Attempting` policy is for.
const fn policy_profile(state: &State) -> Option<ProfileId> {
    match state {
        State::Waiting { profile_id, .. }
        | State::Attempting { profile_id, .. }
        | State::Suspended { profile_id }
        | State::Resuming { profile_id }
        | State::Offline { profile_id, .. } => Some(*profile_id),
        State::Idle | State::GaveUp { .. } => None,
    }
}

/// The Profile id a state names, if any.
const fn state_profile(state: &TunnelState) -> Option<ProfileId> {
    match state {
        TunnelState::Connecting { profile_id }
        | TunnelState::AwaitingOtp { profile_id }
        | TunnelState::Connected { profile_id, .. }
        | TunnelState::Exited { profile_id, .. }
        | TunnelState::Suspended { profile_id, .. } => Some(*profile_id),
        TunnelState::Idle {} | TunnelState::Disconnecting {} => None,
    }
}

/// The `FirstStateTaken` report after the step of `msg`: only for the first state since start
/// (module docs).
fn first_taken(msg: Option<&DriverMsg>, policy: &Policy) -> Option<UiMsg> {
    matches!(msg, Some(DriverMsg::State { first: true, .. })).then(|| UiMsg::FirstStateTaken {
        policy_active: match policy.state() {
            State::Waiting { .. }
            | State::Attempting { .. }
            | State::Suspended { .. }
            | State::Resuming { .. }
            | State::Offline { .. } => true,
            State::Idle | State::GaveUp { .. } => false,
        },
    })
}

/// After a step: sends the policy's view when it differs from `shown`, then the
/// `FirstStateTaken` report of `msg`, if it has one; `false` when the receiver is gone.
fn report(
    sink: &dyn UiSink,
    shown: &mut Option<ReconnectView>,
    msg: Option<&DriverMsg>,
    policy: &Policy,
) -> bool {
    let view = policy.view();
    if view != *shown {
        *shown = view;
        if !sink.send(UiMsg::Reconnect(view)) {
            return false;
        }
    }
    first_taken(msg, policy).is_none_or(|taken| sink.send(taken))
}

async fn sleep_opt<C: Clock>(clock: &C, deadline: Option<Instant>) {
    match deadline {
        Some(at) => clock.sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// The earlier of two optional deadlines.
fn earlier(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, None) => x,
        (None, y) => y,
    }
}

/// What a debounced network event feeds the policy, and whether it kicks a connected Tunnel.
const fn net_input(event: NetEvent) -> (Input<'static>, bool) {
    match event {
        NetEvent::Changed => (Input::NetworkChanged, true),
        NetEvent::Lost => (Input::NetworkLost, false),
        NetEvent::Back => (Input::NetworkBack, true),
    }
}

/// The driver's state besides the policy.
struct Driver<C: Clock> {
    deps: DriverDeps<C>,
    tx: DriverSender,
    running: Option<(AttemptId, Arc<AtomicBool>)>,
    reader: WifiReader,
    trust: TrustWatch,
    trusted_on: bool,
}

impl<C: Clock> Driver<C> {
    /// One Wi-Fi read into the trust watch (a failure is logged and keeps the verdict).
    async fn trust_read(&mut self, now: Instant) -> Option<TrustReport> {
        match self.reader.read(self.trust.want_ssid()).await {
            Ok(reading) => self.trust.on_reading(reading, now),
            Err(f) => {
                tracing::warn!(event = "wifi_read_failed", kind = f.kind());
                self.trust.on_read_failed()
            }
        }
    }

    /// Sends `report` to the main thread and returns the policy input when `on` changed;
    /// `Err(())` when the `UiSink` is closed.
    fn trust_report(&mut self, report: Option<TrustReport>) -> Result<Option<Input<'static>>, ()> {
        let Some(report) = report else {
            return Ok(None);
        };
        tracing::info!(
            event = "trusted_network",
            trusted = report.on(),
            auth = report.auth.kind(),
            disconnect = report.disconnect
        );
        let on = report.on();
        if !self.deps.sink.send(UiMsg::TrustedNetwork(report)) {
            return Err(());
        }
        if on == self.trusted_on {
            return Ok(None);
        }
        self.trusted_on = on;
        Ok(Some(Input::TrustedNetwork { on }))
    }

    /// One policy step with its effects, then the notification rule's notice (task 015);
    /// `false` when the `UiSink` is closed.
    async fn step(
        &mut self,
        policy: &mut Policy,
        watch: &mut Watch,
        input: Input<'_>,
        now: Instant,
        wall: u64,
    ) -> bool {
        let before = policy.state().clone();
        let effects = policy.step(input, now, wall, self.deps.random.as_mut());
        self.run_effects(effects).await;
        match watch
            .step(input, &before, policy.state())
            .and_then(|event| render_notice(&self.deps.profiles, &event))
        {
            Some(notice) => self.deps.sink.send(UiMsg::Notice(notice)),
            None => true,
        }
    }

    /// Carries out the policy's effects (module docs).
    async fn run_effects(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Attempt {
                    id,
                    attempt,
                    profile_id,
                    auth,
                } => {
                    let flag = Arc::new(AtomicBool::new(false));
                    self.running = Some((id, Arc::clone(&flag)));
                    let result = AttemptResult::new(self.tx.clone(), id);
                    start_attempt(&self.deps, profile_id, auth, attempt, flag, result);
                }
                Effect::CancelAttempt(id) => {
                    if let Some((current, flag)) = &self.running
                        && *current == id
                    {
                        flag.store(true, Ordering::SeqCst);
                    }
                }
                Effect::RememberCancel(marked) => {
                    save_marker(self.deps.marker_dir.clone(), marked).await;
                }
            }
        }
    }
}

/// Runs the Reconnect policy until `rx` closes (or the runtime stops); see the module docs.
/// `tx` is the sender of `rx`, given to attempt tasks for their outcomes.
#[allow(
    clippy::too_many_lines,
    reason = "one select loop with one arm per `DriverMsg` variant (014's, 023's and 027's rows)"
)]
pub async fn reconnect_driver<C: Clock>(
    deps: DriverDeps<C>,
    mut rx: mpsc::UnboundedReceiver<DriverMsg>,
    tx: DriverSender,
) {
    let mut policy = Policy::new(load_marker(deps.marker_dir.clone()).await);
    let reader = WifiReader::new(Arc::clone(&deps.wifi), deps.wifi_timeout);
    let trust = TrustWatch::new(&deps.trust_settings);
    let mut d = Driver {
        deps,
        tx,
        running: None,
        reader,
        trust,
        trusted_on: false,
    };
    // The first read, before the first message (module docs).
    let start_now = d.deps.clock.now();
    let found = d.trust_read(start_now).await;
    match d.trust_report(found) {
        Err(()) => return,
        Ok(Some(input)) => {
            let wall = d.deps.clock.wall();
            policy.step(input, start_now, wall, d.deps.random.as_mut());
        }
        Ok(None) => {}
    }
    let mut shown: Option<ReconnectView> = None;
    let mut tunnel: Option<TunnelState> = None;
    let mut debounce = Debounce::new();
    let mut watch = Watch::new();
    loop {
        let deadline = earlier(
            earlier(policy.deadline(), debounce.deadline()),
            d.trust.deadline(),
        );
        // `biased`: a message queued before the deadline is taken before the timer's tick.
        let msg = tokio::select! {
            biased;
            msg = rx.recv() => match msg {
                Some(m) => Some(m),
                None => return,
            },
            () = sleep_opt(&d.deps.clock, deadline) => None,
        };
        let (now, wall) = (d.deps.clock.now(), d.deps.clock.wall());
        let mut inputs: Vec<Input<'_>> = Vec::new();
        let mut net: Option<NetEvent> = None;
        let mut tick = false;
        match &msg {
            Some(DriverMsg::State { state, first }) => {
                tunnel = Some(state.clone());
                inputs.push(Input::State {
                    state,
                    known: state_profile(state)
                        .is_none_or(|id| d.deps.profiles.iter().any(|p| p.id() == id)),
                    first: *first,
                });
            }
            Some(DriverMsg::User(m)) => inputs.push(user_input(*m)),
            Some(DriverMsg::UserConnectEnded) => watch.disarm(),
            Some(DriverMsg::Quit) => inputs.push(Input::Quit),
            Some(DriverMsg::OtpCancelled) => inputs.push(Input::OtpCancelled),
            Some(DriverMsg::Outcome { id, outcome }) => inputs.push(Input::Outcome {
                id: *id,
                outcome: *outcome,
            }),
            Some(DriverMsg::WillSleep) => {
                tracing::info!(event = "system_event", kind = "will_sleep");
                inputs.push(Input::Sleep);
                if matches!(
                    tunnel,
                    Some(TunnelState::Connected { .. } | TunnelState::Connecting { .. })
                ) {
                    tokio::spawn(
                        suspend_task(d.deps.helper.clone(), d.deps.suspend_wait)
                            .with_current_subscriber(),
                    );
                }
            }
            Some(DriverMsg::DidWake) => {
                tracing::info!(event = "system_event", kind = "did_wake");
                d.trust.on_wake(now);
                inputs.push(Input::Wake);
            }
            Some(DriverMsg::WifiChanged) => {
                tracing::debug!(event = "system_event", kind = "wifi_changed");
                d.trust.on_changed(now);
            }
            Some(DriverMsg::TrustSettings(settings)) => {
                let (found, read_now) = d.trust.on_settings(settings);
                let found = if read_now {
                    d.trust_read(now).await
                } else {
                    found
                };
                match d.trust_report(found) {
                    Err(()) => return,
                    Ok(input) => inputs.extend(input),
                }
            }
            Some(DriverMsg::Path(sample)) => {
                tracing::debug!(event = "network_sample", kind = sample.kind());
                net = debounce.sample(sample.clone(), now);
            }
            None => {
                if d.trust.poll(now) {
                    let found = d.trust_read(now).await;
                    match d.trust_report(found) {
                        Err(()) => return,
                        Ok(input) => inputs.extend(input),
                    }
                }
                tick = true;
                net = debounce.poll(now);
            }
            // The list changes; the policy steps only when its own Profile is gone.
            Some(DriverMsg::Profiles(list)) => {
                d.deps.profiles.clone_from(list);
                if let Some(id) = policy_profile(policy.state())
                    && !d.deps.profiles.iter().any(|p| p.id() == id)
                {
                    inputs.push(Input::ProfileGone(id));
                }
            }
        }
        if let Some(event) = net {
            tracing::info!(event = "network_event", kind = event.kind());
            // The trust verdict first, so its policy input comes before the network input.
            let found = match event {
                NetEvent::Lost => d.trust.on_lost(now),
                NetEvent::Changed | NetEvent::Back => d.trust_read(now).await,
            };
            match d.trust_report(found) {
                Err(()) => return,
                Ok(input) => inputs.extend(input),
            }
        }
        // The timer's `Tick` after the turn's trust input, before its network input.
        if tick {
            inputs.push(Input::Tick);
        }
        if let Some(event) = net {
            let (input, kicks) = net_input(event);
            inputs.push(input);
            if kicks && matches!(tunnel, Some(TunnelState::Connected { .. })) {
                tokio::spawn(kick_task(d.deps.helper.clone()).with_current_subscriber());
            }
        }
        for input in inputs {
            if !d.step(&mut policy, &mut watch, input, now, wall).await {
                return;
            }
        }
        if !report(d.deps.sink.as_ref(), &mut shown, msg.as_ref(), &policy) {
            return;
        }
        // Task 027: the answer to a drop, after this turn's view (the sink keeps the order).
        if !send_drop_decision(d.deps.sink.as_ref(), msg.as_ref(), policy.view()) {
            return;
        }
    }
}

/// The policy input of a user step.
const fn user_input(m: UserStepMsg) -> Input<'static> {
    match m.step() {
        UserStep::Connect => Input::UserConnect,
        UserStep::Disconnect => Input::UserDisconnect,
        UserStep::Cancel => Input::Cancel,
    }
}

/// After a turn whose message was a drop (`Exited { was_connected: true }`), sends
/// [`UiMsg::DropDecision`] with the policy's `view`; `false` when the sink is gone.
fn send_drop_decision(
    sink: &dyn UiSink,
    msg: Option<&DriverMsg>,
    view: Option<ReconnectView>,
) -> bool {
    match msg {
        Some(DriverMsg::State {
            state:
                TunnelState::Exited {
                    profile_id,
                    at,
                    was_connected: true,
                    ..
                },
            ..
        }) => sink.send(UiMsg::DropDecision {
            profile_id: *profile_id,
            at: *at,
            view,
        }),
        _ => true,
    }
}

/// The notice of `event` with its Profile's name from `profiles`: logged `notice_emitted`
/// (info), or, for a Profile not in the list, `None` and one `notice_skipped` (debug) line.
/// Both lines carry the kind and the Profile id only.
#[must_use]
pub fn render_notice(profiles: &[Profile], event: &Event) -> Option<Notice> {
    let id = event.profile_id();
    let kind = event.kind().kind();
    let Some(profile) = profiles.iter().find(|p| p.id() == id) else {
        tracing::debug!(event = "notice_skipped", kind, profile_id = %id, reason = "unknown_profile");
        return None;
    };
    tracing::info!(event = "notice_emitted", kind, profile_id = %id);
    Some(Notice::render(event, profile.fields().name()))
}

/// Spawns the attempt of `profile_id` with a `PinnedProfile`; a Profile without a stored pin
/// gets `NoFingerprint` with no task, no Keychain read and no Helper connection (task 013); an unknown one
/// drops `result` (`Failed(TaskEnded)`; the policy starts only for known Profiles).
fn start_attempt<C: Clock>(
    deps: &DriverDeps<C>,
    profile_id: ProfileId,
    auth: Auth,
    attempt: u32,
    flag: Arc<AtomicBool>,
    result: AttemptResult,
) {
    let found = deps.profiles.iter().find(|p| p.id() == profile_id).cloned();
    match found.map(PinnedProfile::try_from) {
        Some(Err(_)) => {
            tracing::info!(
                event = "reconnect_attempt_outcome",
                attempt,
                outcome = AttemptOutcome::NoFingerprint.kind()
            );
            result.send(AttemptOutcome::NoFingerprint);
        }
        Some(Ok(profile)) => {
            tokio::spawn(
                attempt_task(
                    deps.helper.clone(),
                    profile,
                    Arc::clone(&deps.store),
                    auth,
                    attempt,
                    flag,
                    Arc::clone(&deps.sink),
                    result,
                )
                .with_current_subscriber(),
            );
        }
        None => drop(result),
    }
}

/// The will-sleep `Suspend` (task 014): one command, its reply awaited at most `wait`; logs the
/// outcome by kind (closed table in the module docs). Never retried.
pub async fn suspend_task(helper: HelperEndpoint, wait: Duration) {
    match tokio::time::timeout(wait, helper_client::command(&helper, &Request::Suspend {})).await {
        Err(_) => tracing::warn!(event = "suspend_reply_timeout"),
        Ok(Ok(Reply::Suspended { how })) => tracing::info!(event = "suspend_done", how = ?how),
        Ok(Ok(Reply::Refused { error })) => {
            tracing::info!(event = "suspend_refused", error = ?error);
        }
        Ok(Ok(_)) => tracing::warn!(event = "suspend_failed", kind = "bad_reply"),
        Ok(Err(e)) => tracing::warn!(event = "suspend_failed", kind = e.kind()),
    }
}

/// The network-change `Kick` (task 014): one command; logs the outcome by kind. Never retried.
pub async fn kick_task(helper: HelperEndpoint) {
    match helper_client::command(&helper, &Request::Kick {}).await {
        Ok(Reply::Kicked {}) => tracing::info!(event = "kick_done"),
        Ok(Reply::Refused {
            error: TunnelError::Busy,
        }) => tracing::debug!(event = "kick_busy"),
        Ok(Reply::Refused { error }) => tracing::info!(event = "kick_refused", error = ?error),
        Ok(_) => tracing::warn!(event = "kick_failed", kind = "bad_reply"),
        Err(e) => tracing::warn!(event = "kick_failed", kind = e.kind()),
    }
}

/// The one outcome of an attempt: [`AttemptResult::send`] sends it; dropping it unsent sends
/// `Failed(TaskEnded)`; [`AttemptResult::cancelled`] sends nothing.
pub struct AttemptResult {
    tx: DriverSender,
    id: AttemptId,
    done: bool,
}

impl AttemptResult {
    /// The result of attempt `id`, sent to `tx`.
    #[must_use]
    pub const fn new(tx: DriverSender, id: AttemptId) -> Self {
        Self {
            tx,
            id,
            done: false,
        }
    }

    /// Sends `outcome`.
    pub fn send(mut self, outcome: AttemptOutcome) {
        self.done = true;
        let _ = self.tx.send(DriverMsg::Outcome {
            id: self.id,
            outcome,
        });
    }

    /// The attempt was cancelled: nothing is sent (the policy already left it).
    pub fn cancelled(mut self) {
        self.done = true;
    }
}

impl Drop for AttemptResult {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.tx.send(DriverMsg::Outcome {
                id: self.id,
                outcome: AttemptOutcome::Failed(FailKind::TaskEnded),
            });
        }
    }
}

/// The outcome of a password read error (closed table in the module docs).
#[must_use]
pub const fn outcome_of_read(e: CredentialError) -> AttemptOutcome {
    match e {
        CredentialError::NotFound => AttemptOutcome::NoPassword,
        CredentialError::Locked => AttemptOutcome::KeychainLocked,
        CredentialError::AccessDenied => AttemptOutcome::KeychainDenied,
        CredentialError::InvalidInput(_)
        | CredentialError::InvalidCookie(_)
        | CredentialError::InvalidTotp
        | CredentialError::Other(_) => AttemptOutcome::Failed(FailKind::KeychainError),
    }
}

/// The outcome of a `Connect` reply (closed table in the module docs).
#[must_use]
#[allow(
    clippy::match_same_arms,
    reason = "the `Busy` row is listed on its own (task 013), as the module table lists it"
)]
pub const fn outcome_of_reply(reply: &Result<Reply, ClientError>) -> AttemptOutcome {
    match reply {
        Ok(Reply::Connecting { .. }) => AttemptOutcome::Sent,
        Ok(Reply::Refused {
            error: TunnelError::AlreadyConnected,
        }) => AttemptOutcome::AlreadyConnected,
        Ok(Reply::Refused {
            error: TunnelError::OpenconnectUnavailable { .. },
        }) => AttemptOutcome::Failed(FailKind::OpenconnectUnavailable),
        Ok(Reply::Refused {
            error: TunnelError::SpawnFailed,
        }) => AttemptOutcome::Failed(FailKind::SpawnFailed),
        Ok(Reply::Refused {
            error: TunnelError::KillSwitchFailed,
        }) => AttemptOutcome::Failed(FailKind::KillSwitchFailed),
        // A fingerprint probe holds the slot (task 013): a counted failure, retried after the
        // next delay (a probe ends within 20 s).
        Ok(Reply::Refused {
            error: TunnelError::Busy,
        }) => AttemptOutcome::Failed(FailKind::Unreachable),
        _ => AttemptOutcome::Failed(FailKind::Unreachable),
    }
}

/// Runs one attempt and reports it through `result` (see the module docs); its `Connect` frame
/// is announced on `sink` (`connect_frame`).
#[allow(
    clippy::too_many_arguments,
    reason = "the attempt's inputs, each owned by the spawned task"
)]
pub async fn attempt_task(
    helper: HelperEndpoint,
    profile: PinnedProfile,
    store: Arc<dyn CredentialStore>,
    auth: Auth,
    attempt: u32,
    cancel: Arc<AtomicBool>,
    sink: Arc<dyn UiSink>,
    result: AttemptResult,
) {
    if let Some(outcome) =
        run_attempt(&helper, profile, store, auth, attempt, &cancel, &*sink).await
    {
        tracing::info!(
            event = "reconnect_attempt_outcome",
            attempt,
            outcome = outcome.kind()
        );
        result.send(outcome);
    } else {
        tracing::info!(event = "reconnect_attempt_cancelled", attempt);
        result.cancelled();
    }
}

/// The outcome of an SSO Profile's cookie read error (task 020; closed table in the module
/// docs): no usable cookie → `SignInNeeded`.
#[must_use]
pub const fn sso_outcome_of_read(e: CredentialError) -> AttemptOutcome {
    match e {
        CredentialError::NotFound | CredentialError::InvalidCookie(_) => {
            AttemptOutcome::SignInNeeded
        }
        CredentialError::Locked => AttemptOutcome::KeychainLocked,
        CredentialError::AccessDenied => AttemptOutcome::KeychainDenied,
        CredentialError::InvalidInput(_)
        | CredentialError::InvalidTotp
        | CredentialError::Other(_) => AttemptOutcome::Failed(FailKind::KeychainError),
    }
}

/// An SSO Profile's secret (task 020): the stored Session cookie only, never the password.
async fn read_sso_secret(
    id: ProfileId,
    store: Arc<dyn CredentialStore>,
    auth: Auth,
) -> Result<(Secret, &'static str), AttemptOutcome> {
    match auth {
        Auth::CookieFirst => match spawn_blocking_traced(move || store.get_cookie(id)).await {
            Ok(Ok(cookie)) => Ok((Secret::Cookie(cookie), "cookie")),
            Ok(Err(e)) => Err(sso_outcome_of_read(e)),
            Err(_) => Err(AttemptOutcome::Failed(FailKind::KeychainError)),
        },
        Auth::Password => Err(AttemptOutcome::SignInNeeded),
    }
}

async fn read_secret(
    profile: &Profile,
    store: Arc<dyn CredentialStore>,
    auth: Auth,
) -> Result<(Secret, &'static str), AttemptOutcome> {
    let id = profile.id();
    match profile.fields().auth() {
        ProfileAuth::Sso => return read_sso_secret(id, store, auth).await,
        ProfileAuth::Password => {}
    }
    if auth == Auth::CookieFirst {
        let s = Arc::clone(&store);
        match spawn_blocking_traced(move || next_auth(id, &*s)).await {
            Ok(NextAuth::Cookie(cookie)) => return Ok((Secret::Cookie(cookie), "cookie")),
            Ok(NextAuth::Password) => {}
            Err(_) => return Err(AttemptOutcome::Failed(FailKind::KeychainError)),
        }
    }
    let username = profile.fields().username().clone();
    match spawn_blocking_traced(move || store.get(id, &username)).await {
        Ok(Ok(password)) => Ok((Secret::Password(WirePassword::from(password)), "password")),
        Ok(Err(e)) => Err(outcome_of_read(e)),
        Err(_) => Err(AttemptOutcome::Failed(FailKind::KeychainError)),
    }
}

async fn run_attempt(
    helper: &HelperEndpoint,
    profile: PinnedProfile,
    store: Arc<dyn CredentialStore>,
    auth: Auth,
    attempt: u32,
    cancel: &AtomicBool,
    sink: &dyn UiSink,
) -> Option<AttemptOutcome> {
    if cancel.load(Ordering::SeqCst) {
        return None;
    }
    let (secret, kind) = match read_secret(profile.profile(), store, auth).await {
        Ok(s) => s,
        Err(outcome) => return Some(outcome),
    };
    tracing::info!(event = "reconnect_attempt_auth", attempt, auth = kind);
    let Ok(frame) = connect_frame(profile, secret, sink) else {
        return Some(AttemptOutcome::Failed(FailKind::Unreachable));
    };
    if cancel.load(Ordering::SeqCst) {
        return None;
    }
    let reply = helper_client::command_frame(helper, &frame).await;
    Some(outcome_of_reply(&reply))
}

#[cfg(test)]
#[path = "reconnect_tests.rs"]
mod tests;
