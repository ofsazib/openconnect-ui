//! Task 019 T33–T45: the controller answering the code prompt from a stored TOTP secret, with
//! the fake Helper, a recording credential store and a scripted clock, driven message by message
//! on the test thread.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/fake_helper.rs"]
#[allow(dead_code, reason = "this binary uses a part of the fake Helper")]
mod fake_helper;
#[path = "support/hotkeys.rs"]
mod hotkeys;
#[path = "support/launcher.rs"]
#[allow(
    dead_code,
    reason = "the support module is shared with reconnect_flow, which uses the rest"
)]
mod launcher;
#[path = "support/notifier.rs"]
#[allow(dead_code, reason = "this binary uses a part of the fake notifier")]
mod notifier;
#[path = "support/recording.rs"]
mod recording;
#[path = "support/wifi.rs"]
#[allow(dead_code, reason = "the support module is shared with trusted_flow")]
mod wifi;

use std::collections::VecDeque;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::totp::TotpClock;
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop, WindowWish, wall_now};
use fake_helper::{FakeHelper, Script};
use ocui_core::credentials::{CredentialError, CredentialStore as _};
use ocui_core::ipc::{ExitKind, ExitReason, OtpLabel, Reply, TunnelError, TunnelState};
use ocui_core::otp_auto::TotpOutcome;
use ocui_core::otp_prompt::{OtpMsg, OtpView};
use ocui_core::profile::ProfileId;
use ocui_core::redact::ExposeSecret;
use ocui_core::settings_model;
use ocui_core::totp::{code_at, counter_at, parse_input};
use ocui_core::ui_model::QuitChoice;
use ocui_test_support::capture_logs;
use recording::{Recording, TempRepo};

const WAIT: Duration = Duration::from_secs(10);
/// The RFC 6238 SHA1 key (`12345678901234567890`).
const SHA1_KEY: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
/// The RFC 6238 SHA256 key (`12345678901234567890123456789012`).
const SHA256_KEY: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZA";
const OTHER_KEY: &str = "JBSWY3DPEHPK3PXP";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

struct FakeDesktop {
    front: Arc<AtomicBool>,
}

impl Desktop for FakeDesktop {
    fn app_in_front(&self) -> bool {
        self.front.load(Ordering::SeqCst)
    }
    fn ask_quit(&self) -> QuitChoice {
        QuitChoice::KeepRunning
    }
    fn open_folder(&self, _: &Path) -> bool {
        true
    }
    fn choose_xml_file(&self) -> Option<std::path::PathBuf> {
        None
    }
    fn mismatch_alert(&self, _name: &str) -> ocui_core::trust_model::MismatchChoice {
        ocui_core::trust_model::MismatchChoice::Cancel
    }
}

struct NoLoginItem;

impl ocui_core::login_item::LoginItem for NoLoginItem {
    fn status(&self) -> isize {
        0
    }
    fn register(&self) -> Result<(), ocui_core::login_item::LoginItemError> {
        Ok(())
    }
    fn unregister(&self) -> Result<(), ocui_core::login_item::LoginItemError> {
        Ok(())
    }
    fn open_login_items(&self) {}
    fn location(&self) -> ocui_core::login_item::AppLocation {
        ocui_core::login_item::AppLocation::NotBundled
    }
}

struct ChanSink(Mutex<Sender<UiMsg>>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.lock().unwrap().send(msg).is_ok()
    }
}

/// A scripted clock: each `unix_millis` takes the next scripted time (the last one repeats);
/// each `sleep` is recorded, and the first sleep after [`FakeClock::hold_next`] waits until the
/// test releases it (it signals when it starts waiting).
#[derive(Default)]
struct FakeClock {
    times: Mutex<VecDeque<u64>>,
    last: Mutex<u64>,
    sleeps: Mutex<Vec<Duration>>,
    hold: Mutex<Option<(Sender<()>, tokio::sync::oneshot::Receiver<()>)>>,
}

impl FakeClock {
    fn at(&self, ms: &[u64]) {
        self.times.lock().unwrap().extend(ms.iter().copied());
    }
    /// Holds the next sleep; returns "entered" and the release.
    fn hold_next(&self) -> (Receiver<()>, tokio::sync::oneshot::Sender<()>) {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        *self.hold.lock().unwrap() = Some((entered_tx, release_rx));
        (entered_rx, release_tx)
    }
    fn sleeps(&self) -> Vec<Duration> {
        self.sleeps.lock().unwrap().clone()
    }
}

impl TotpClock for FakeClock {
    fn unix_millis(&self) -> u64 {
        let mut last = self.last.lock().unwrap();
        if let Some(t) = self.times.lock().unwrap().pop_front() {
            *last = t;
        }
        *last
    }
    fn sleep(&self, d: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        self.sleeps.lock().unwrap().push(d);
        match self.hold.lock().unwrap().take() {
            Some((entered, release)) => {
                let _ = entered.send(());
                Box::pin(async move {
                    let _ = release.await;
                })
            }
            None => Box::pin(async {}),
        }
    }
}

struct H {
    ctl: Option<Controller>,
    rx: Receiver<UiMsg>,
    creds: Arc<Recording>,
    fake: FakeHelper,
    clock: Arc<FakeClock>,
    work: ProfileId,
    home: ProfileId,
    /// An SSO Profile (task 020).
    corp: ProfileId,
    handled: Vec<String>,
    /// Messages a pump handled while it waited for another kind (task 030.01: the job's result
    /// and the Helper's stream arrive in either order); a later pump for their kind takes them
    /// from here, without handling them twice.
    skipped: Vec<UiMsg>,
    notifier: notifier::RecordingNotifier,
}

fn harness() -> H {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut repo = TempRepo::new();
    let work = repo.seed_with("Work", "alice", "vpn.example.com", Some(PIN));
    let home = repo.seed_with("Home", "bob", "home.example.com", Some(PIN));
    let corp = repo
        .store
        .add(&ocui_core::profile::ProfileInput {
            name: "Corp".into(),
            server_url: "corp.example.com".into(),
            username: "carol".into(),
            server_fingerprint: Some(PIN.into()),
            auth: Some("sso".into()),
            ..ocui_core::profile::ProfileInput::default()
        })
        .unwrap();
    let profiles = repo.store.list().to_vec();
    let creds = Recording::new();
    let (tx, rx) = mpsc::channel();
    let notifier = notifier::RecordingNotifier::new(notifier::Mode::Grant);
    let clock = Arc::new(FakeClock::default());
    let ctl = Controller::new(ControllerDeps {
        helper: HelperEndpoint::socket(fake.path().to_str().unwrap().parse().unwrap()),
        profiles,
        profiles_unreadable: false,
        store: creds.clone(),
        profile_repo: Box::new(repo),
        app_settings: ocui_core::settings_model::AppSnapshot::of(
            ocui_core::settings::AppSettings::default(),
            None,
        ),
        settings_repo: Box::new(agent::runtime::settings_worker::UnavailableSettingsRepo(
            std::io::ErrorKind::NotFound,
        )),
        desktop: Box::new(FakeDesktop {
            front: Arc::new(AtomicBool::new(false)),
        }),
        sink: Arc::new(ChanSink(Mutex::new(tx))),
        log_dir: None,
        now: Instant::now(),
        first_event_deadline: Duration::from_secs(5),
        backoff_unit: Duration::from_millis(1),
        clock: agent::runtime::reconnect::SystemClock,
        random: Box::new(agent::runtime::reconnect::StdRandom::new()),
        marker_dir: None,
        login_item: Arc::new(NoLoginItem),
        monitors: Vec::new(),
        suspend_wait: Duration::from_secs(10),
        notifier: notifier.boxed(),
        totp_clock: clock.clone(),
        launcher: launcher::FakeLauncher::new(),
        sso_deadline: Duration::from_secs(300),
        wifi: wifi::none(),
        wifi_timeout: std::time::Duration::from_secs(2),
        location: wifi::no_location(),
        history: agent::runtime::history_worker::HistoryDeps::none(),
        hotkeys: hotkeys::FakeHotkeys::new().boxed(),
        helper_setup: None,
    })
    .unwrap();
    let mut h = H {
        ctl: Some(ctl),
        rx,
        creds,
        fake,
        clock,
        work,
        home,
        corp,
        handled: Vec::new(),
        skipped: Vec::new(),
        notifier,
    };
    h.pump_until(|m| matches!(m, UiMsg::State(_)));
    // The driver's one report on the first state (task 022) comes after it; taking it here keeps
    // the messages each test then waits for in a fixed order.
    h.pump_until(|m| matches!(m, UiMsg::FirstStateTaken { .. }));
    h
}

/// The 6-digit SHA1 code of `key` for `counter`.
fn code(key: &str, counter: u64) -> String {
    code_at(&parse_input(key).unwrap(), counter)
        .expose_secret()
        .to_owned()
}

fn provide(code: &str) -> String {
    format!(r#"{{"type":"ProvideOtp","code":"{code}"}}"#)
}

impl H {
    fn ctl(&mut self) -> &mut Controller {
        self.ctl.as_mut().unwrap()
    }
    fn handle_at(&mut self, msg: UiMsg, t: Instant) -> Control {
        self.handled.push(format!("{msg:?}"));
        self.ctl().handle(msg, t, wall_now())
    }
    fn handle(&mut self, msg: UiMsg) -> Control {
        self.handle_at(msg, Instant::now())
    }
    fn next(&mut self) -> UiMsg {
        self.rx.recv_timeout(WAIT).expect("no message within 10 s")
    }
    fn pump_until(&mut self, pred: impl Fn(&UiMsg) -> bool) -> UiMsg {
        if let Some(i) = self.skipped.iter().position(&pred) {
            return self.skipped.remove(i);
        }
        loop {
            let msg = self.next();
            let hit = pred(&msg);
            let copy = msg.clone();
            self.handle(msg);
            if hit {
                return copy;
            }
            self.skipped.push(copy);
        }
    }
    /// Pumps until the next `TotpDone` and returns its outcome.
    fn done(&mut self) -> TotpOutcome {
        match self.pump_until(|m| matches!(m, UiMsg::TotpDone { .. })) {
            UiMsg::TotpDone { outcome, .. } => outcome,
            _ => unreachable!(),
        }
    }
    fn state(&mut self, state: TunnelState) {
        self.fake.publish(&Reply::StateChanged { state });
        self.pump_until(|m| matches!(m, UiMsg::State(_)));
    }
    fn store_totp(&self, id: ProfileId, input: &str) {
        self.creds
            .inner
            .set_totp(id, &parse_input(input).unwrap())
            .unwrap();
    }
    /// `Connecting{p}`, then the code request for `p` (`OtpRequested`, handled at `t`) and
    /// `AwaitingOtp{p}`.
    fn request_at(&mut self, p: ProfileId, t: Instant) {
        self.state(TunnelState::Connecting { profile_id: p });
        self.fake.publish(&Reply::OtpRequested {
            profile_id: p,
            label: OtpLabel::from_line(b"PLANTED-label-019 code: ").unwrap(),
        });
        let msg = self.next();
        assert!(matches!(msg, UiMsg::OtpRequested { .. }), "{msg:?}");
        self.handle_at(msg, t);
        self.state(TunnelState::AwaitingOtp { profile_id: p });
    }
    fn request(&mut self, p: ProfileId) {
        self.request_at(p, Instant::now());
    }
    fn view(&self) -> Option<OtpView> {
        self.ctl.as_ref().unwrap().otp_view(Instant::now())
    }
    fn provided(&self) -> Vec<String> {
        self.fake
            .of_kind("ProvideOtp")
            .into_iter()
            .map(|f| String::from_utf8(f.raw).unwrap())
            .collect()
    }
    fn exited(&mut self, p: ProfileId, reason: ExitReason) {
        self.state(TunnelState::Exited {
            profile_id: p,
            reason,
            at: wall_now(),
            was_connected: false,
        });
        self.state(TunnelState::Idle {});
    }
    fn connected(&mut self, p: ProfileId) {
        self.state(TunnelState::Connected {
            profile_id: p,
            ip: "10.0.0.1".parse().unwrap(),
            since: wall_now(),
        });
    }
    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

/// T33 (AC4): a stored TOTP answers the request with the current code; no dialog, no notice.
#[test]
fn stored_totp_answers_without_dialog() {
    let mut h = harness();
    let w = h.work;
    h.store_totp(w, SHA1_KEY);
    h.clock.at(&[1_234_567_890_000]);
    h.fake
        .script(Script::Reply(Reply::Connecting { profile_id: w }));
    h.request(w);
    assert_eq!(h.done(), TotpOutcome::Sent);
    assert_eq!(h.provided(), [provide("005924")]);
    assert!(h.view().is_none());
    assert_eq!(h.ctl().take_otp_wish(), WindowWish::None);
    assert_eq!(h.notifier.posts(), Vec::new());
    assert_eq!(h.notifier.requests(), 0, "no notice was even asked for");
    assert_eq!(h.clock.sleeps(), Vec::<Duration>::new());
    h.shutdown();
}

/// T34 (AC4, D13): with less than 3 s left the next period's code is sent at its start.
#[test]
fn waits_for_next_period() {
    let rows: [(u64, &[Duration], String); 3] = [
        (
            1_111_111_109_000,
            &[Duration::from_millis(1000)],
            "050471".to_owned(),
        ),
        (1_234_567_887_000, &[], code(SHA1_KEY, 41_152_262)),
        (
            1_234_567_887_001,
            &[Duration::from_millis(2999)],
            code(SHA1_KEY, 41_152_263),
        ),
    ];
    for (t, sleeps, want) in rows {
        let mut h = harness();
        let w = h.work;
        h.store_totp(w, SHA1_KEY);
        h.clock.at(&[t]);
        h.fake
            .script(Script::Reply(Reply::Connecting { profile_id: w }));
        h.request(w);
        assert_eq!(h.done(), TotpOutcome::Sent, "{t}");
        assert_eq!(h.clock.sleeps(), sleeps, "{t}");
        assert_eq!(h.provided(), [provide(&want)], "{t}");
        h.shutdown();
    }
}

/// T35 (AC4): an `otpauth` SHA256 / 8-digit secret gives the RFC vector.
#[test]
fn eight_digit_sha256() {
    let mut h = harness();
    let w = h.work;
    h.store_totp(
        w,
        &format!("otpauth://totp/ACME:alice?secret={SHA256_KEY}&algorithm=SHA256&digits=8"),
    );
    h.clock.at(&[1_234_567_890_000]);
    h.fake
        .script(Script::Reply(Reply::Connecting { profile_id: w }));
    h.request(w);
    assert_eq!(h.done(), TotpOutcome::Sent);
    assert_eq!(h.provided(), [provide("91819424")]);
    h.shutdown();
}

/// Requests a code for `p` and answers it automatically (`Sent`).
fn auto_round(h: &mut H, p: ProfileId) {
    h.clock.at(&[1_234_567_890_000]);
    h.fake
        .script(Script::Reply(Reply::Connecting { profile_id: p }));
    h.request(p);
    assert_eq!(h.done(), TotpOutcome::Sent);
    assert!(h.view().is_none());
}

/// Requests a code for `p` and expects the dialog (no automatic answer).
fn manual_round(h: &mut H, p: ProfileId) {
    let before = h.provided().len();
    h.request(p);
    assert!(h.view().is_some(), "the dialog is open");
    assert_eq!(h.ctl().take_otp_wish(), WindowWish::Show);
    assert_eq!(h.provided().len(), before, "no automatic code");
    assert!(
        !h.handled.iter().any(|m| m.starts_with("TotpDone")),
        "no Keychain read for a manual round"
    );
}

/// T36 (AC5, D3): a rejected automatic code makes the next request manual; a success makes it
/// automatic again; `OtpTimeout` is not a rejection.
#[test]
fn rejected_then_manual_then_auto() {
    for reason in [ExitReason::AuthFailed, ExitReason::UnexpectedPrompt] {
        let mut h = harness();
        let w = h.work;
        h.store_totp(w, SHA1_KEY);
        auto_round(&mut h, w);
        h.exited(w, reason.clone());
        h.handled.clear();
        manual_round(&mut h, w);
        match h.ctl().otp_edit() {
            Some(settings_model::Secret::Edit(b)) => {
                b.insert_text("123456", 0);
            }
            _ => panic!("the field is not editable"),
        }
        h.fake
            .script(Script::Reply(Reply::Connecting { profile_id: w }));
        h.handle(UiMsg::Otp(OtpMsg::Connect));
        h.pump_until(|m| matches!(m, UiMsg::OtpSent(_)));
        h.connected(w);
        h.exited(
            w,
            ExitReason::Exited {
                code_or_signal: ExitKind::Code(0),
            },
        );
        auto_round(&mut h, w);
        h.shutdown();
    }
    let mut h = harness();
    let w = h.work;
    h.store_totp(w, SHA1_KEY);
    auto_round(&mut h, w);
    h.exited(w, ExitReason::OtpTimeout);
    auto_round(&mut h, w);
    h.shutdown();
}

/// T37: `Exited{AuthFailed}` handled before the task's `TotpDone(Sent)` still makes the next
/// request manual (the Profile is marked answered when the task starts).
#[test]
fn auth_failed_before_done_message() {
    let mut h = harness();
    let w = h.work;
    h.store_totp(w, SHA1_KEY);
    h.clock.at(&[1_234_567_890_000]);
    h.fake
        .script(Script::Reply(Reply::Connecting { profile_id: w }));
    h.request(w);
    h.fake.wait_for("ProvideOtp", 1);
    // The task's `TotpDone` may already wait in the channel: handle the exit first.
    h.handle(UiMsg::State(TunnelState::Exited {
        profile_id: w,
        reason: ExitReason::AuthFailed,
        at: wall_now(),
        was_connected: false,
    }));
    assert_eq!(h.done(), TotpOutcome::Sent);
    h.state(TunnelState::Idle {});
    h.handled.clear();
    manual_round(&mut h, w);
    h.shutdown();
}

/// T38 (AC6, D11): every Keychain error opens 018's dialog with its countdown from the request.
#[test]
fn keychain_errors_open_dialog() {
    let errors = [
        None,
        Some(CredentialError::Locked),
        Some(CredentialError::AccessDenied),
        Some(CredentialError::InvalidTotp),
        Some(CredentialError::Other(-1)),
    ];
    for e in errors {
        let mut h = harness();
        let w = h.work;
        match e {
            None => {}
            Some(e) => {
                h.store_totp(w, SHA1_KEY);
                h.creds.fail("get_totp", e);
            }
        }
        let t = Instant::now();
        h.request_at(w, t);
        assert_eq!(
            h.done(),
            TotpOutcome::Unavailable(e.unwrap_or(CredentialError::NotFound)),
            "{e:?}"
        );
        let v = h
            .ctl
            .as_ref()
            .unwrap()
            .otp_view(t + Duration::from_secs(10))
            .unwrap();
        assert_eq!(v.countdown, "50 s left", "{e:?}");
        assert_eq!(v.title, "Code for Work");
        assert_eq!(h.provided(), Vec::<String>::new());
        h.pump_until(|m| matches!(m, UiMsg::NoticeAuth(_)));
        let posts = h.notifier.posts();
        assert_eq!(posts.len(), 1, "the code notice of 018");
        assert_eq!(posts[0].title, "Code needed for Work");
        h.shutdown();
    }
}

/// T39 (D10): a send the Helper refuses (other than `NotAwaitingOtp`) or a closed connection
/// opens the dialog; `NotAwaitingOtp` does not.
#[test]
fn send_outcomes() {
    for (script, want, dialog) in [
        (
            Script::Reply(Reply::Refused {
                error: TunnelError::NotConnected,
            }),
            TotpOutcome::SendFailed,
            true,
        ),
        (Script::Close, TotpOutcome::SendFailed, true),
        (
            Script::Reply(Reply::Refused {
                error: TunnelError::NotAwaitingOtp,
            }),
            TotpOutcome::NotAwaiting,
            false,
        ),
    ] {
        let mut h = harness();
        let w = h.work;
        h.store_totp(w, SHA1_KEY);
        h.clock.at(&[1_234_567_890_000]);
        h.fake.script(script);
        h.request(w);
        assert_eq!(h.done(), want);
        assert_eq!(h.view().is_some(), dialog, "{want:?}");
        h.shutdown();
    }
}

/// T40 (G4, concurrency): P1's task waits (gated) while P1's request ends and P2 asks; when P1's
/// task wakes it finds its token dead and sends nothing; only P2's code reaches the Helper.
#[test]
fn stale_wait_never_crosses_profiles() {
    let mut h = harness();
    let (w, home) = (h.work, h.home);
    h.store_totp(w, SHA1_KEY);
    h.store_totp(home, OTHER_KEY);
    // P1 at 29 s into its period (waits), P2 at 10 s into another (answers at once).
    h.clock.at(&[1_234_567_919_000, 1_234_567_900_000]);
    let (entered, release) = h.clock.hold_next();
    h.request(w);
    entered.recv_timeout(WAIT).expect("P1's task never slept");
    h.exited(w, ExitReason::OtpTimeout);
    h.fake
        .script(Script::Reply(Reply::Connecting { profile_id: home }));
    h.request(home);
    assert_eq!(h.done(), TotpOutcome::Sent);
    release.send(()).unwrap();
    assert_eq!(h.done(), TotpOutcome::Stale);
    assert_eq!(
        h.provided(),
        [provide(&code(OTHER_KEY, counter_at(1_234_567_900)))]
    );
    h.shutdown();
}

/// T41 (§8): two Profiles' requests are each answered from their own secret.
#[test]
fn two_profiles_own_secrets() {
    let mut h = harness();
    let (w, home) = (h.work, h.home);
    h.store_totp(w, SHA1_KEY);
    h.store_totp(home, OTHER_KEY);
    auto_round(&mut h, w);
    h.exited(
        w,
        ExitReason::Exited {
            code_or_signal: ExitKind::Code(0),
        },
    );
    auto_round(&mut h, home);
    let c = counter_at(1_234_567_890);
    assert_eq!(
        h.provided(),
        [provide(&code(SHA1_KEY, c)), provide(&code(OTHER_KEY, c))]
    );
    h.shutdown();
}

/// T42 (§13, §4c): the Keychain read runs on a runtime thread, never the controller's thread.
#[test]
fn keychain_read_off_main() {
    let mut h = harness();
    let w = h.work;
    h.store_totp(w, SHA1_KEY);
    let _ = h.creds.take_threads();
    auto_round(&mut h, w);
    let threads: Vec<_> = h
        .creds
        .take_threads()
        .into_iter()
        .filter(|(op, _)| *op == "get_totp")
        .collect();
    assert_eq!(threads.len(), 1);
    let me = std::thread::current().name().unwrap_or("").to_owned();
    assert_ne!(threads[0].1, me);
    assert_eq!(threads[0].1, "agent-runtime");
    h.shutdown();
}

/// T43 (AC7, G2): the planted secret and its code appear only in the `ProvideOtp` frame.
#[test]
fn planted_secret_and_code_absent() {
    const KEY: &str = "PLANTEDKEYQQQQQQ";
    let logs = capture_logs();
    let mut h = harness();
    let w = h.work;
    h.store_totp(w, KEY);
    auto_round(&mut h, w);
    let c = code(KEY, counter_at(1_234_567_890));
    let text = logs.text();
    assert!(text.contains("event=\"totp_answer\""), "{text}");
    assert!(!text.contains("PLANTED") && !text.contains(&c), "{text}");
    for f in h.fake.frames() {
        let raw = String::from_utf8_lossy(&f.raw).to_string();
        assert!(!raw.contains("PLANTEDKEY"), "{}", f.kind);
        if f.kind == "ProvideOtp" {
            assert_eq!(raw, provide(&c));
        } else {
            assert!(!raw.contains(&c), "{}", f.kind);
        }
    }
    for m in &h.handled {
        assert!(!m.contains("PLANTED") && !m.contains(&c), "{m}");
    }
    h.shutdown();
}

/// T44 (G4): Quit while the task waits: nothing is sent.
#[test]
fn quit_while_waiting_sends_nothing() {
    let mut h = harness();
    let w = h.work;
    h.store_totp(w, SHA1_KEY);
    h.clock.at(&[1_234_567_919_000]);
    let (entered, release) = h.clock.hold_next();
    h.request(w);
    entered.recv_timeout(WAIT).unwrap();
    assert!(matches!(
        h.handle(UiMsg::Menu("quit".to_owned())),
        Control::Exit(_)
    ));
    release.send(()).unwrap();
    let outcome = loop {
        if let UiMsg::TotpDone { outcome, .. } = h.next() {
            break outcome;
        }
    };
    assert_eq!(outcome, TotpOutcome::Stale);
    assert_eq!(h.provided(), Vec::<String>::new());
    h.shutdown();
}

/// T45 (G4): the Helper going down while the task waits: nothing is sent.
#[test]
fn helper_down_while_waiting_sends_nothing() {
    let mut h = harness();
    let w = h.work;
    h.store_totp(w, SHA1_KEY);
    h.clock.at(&[1_234_567_919_000]);
    let (entered, release) = h.clock.hold_next();
    h.request(w);
    entered.recv_timeout(WAIT).unwrap();
    h.handle(UiMsg::HelperDown);
    release.send(()).unwrap();
    assert_eq!(h.done(), TotpOutcome::Stale);
    assert_eq!(h.provided(), Vec::<String>::new());
    assert!(h.view().is_none());
    h.shutdown();
}

/// T50 (task 020, D15, G4 widened): the automatic answer runs only for a Profile listed with
/// `Password`; an SSO Profile (or an id not listed) gets 018's dialog at once, with no Keychain
/// read of its TOTP secret and no code sent, even with a TOTP item stored for it.
#[test]
fn sso_profile_never_answers_automatically() {
    // Password: the automatic answer (019).
    let mut h = harness();
    let w = h.work;
    h.store_totp(w, SHA1_KEY);
    h.clock.at(&[1_234_567_890_000]);
    h.fake
        .script(Script::Reply(Reply::Connecting { profile_id: w }));
    h.request(w);
    assert_eq!(h.done(), TotpOutcome::Sent);
    assert_eq!(h.provided(), [provide("005924")]);
    h.shutdown();
    // SSO, and an id not in the list: the dialog, no TOTP read.
    let stranger = ProfileId::parse("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa9").unwrap();
    for (row, sso) in [("sso", true), ("not listed", false)] {
        let mut h = harness();
        let p = if sso { h.corp } else { stranger };
        h.store_totp(p, SHA1_KEY);
        let _ = h.creds.take_log();
        h.request(p);
        if sso {
            let v = h.view().expect("the dialog opens at once");
            assert_eq!(v.title, "Code for Corp", "{row}");
        }
        // Anything the controller spawned would have sent its `TotpDone` by now: give it time,
        // then check nothing arrived.
        std::thread::sleep(Duration::from_millis(200));
        while let Ok(msg) = h.rx.try_recv() {
            assert!(!matches!(msg, UiMsg::TotpDone { .. }), "{row}: {msg:?}");
            h.handle(msg);
        }
        assert!(
            !h.handled.iter().any(|m| m.starts_with("TotpDone")),
            "{row}"
        );
        let log = h.creds.take_log();
        assert!(
            !log.iter().any(|c| c.starts_with("get_totp")),
            "{row}: {log:?}"
        );
        assert_eq!(h.provided(), Vec::<String>::new(), "{row}");
        h.shutdown();
    }
}
