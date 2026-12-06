//! Task 018 T55, T80–T84: the controller with the code dialog, the real Reconnect policy
//! driver and the fake Helper, driven message by message on the test thread.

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

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop, WindowWish, wall_now};
use fake_helper::{FakeHelper, Script};
use ocui_core::credentials::{CredentialStore as _, Password};
use ocui_core::ipc::{ExitKind, ExitReason, OtpLabel, Reply, TunnelState};
use ocui_core::otp_prompt::{OtpMsg, OtpView};
use ocui_core::profile::{ProfileId, Username};
use ocui_core::reconnect::{GiveUpReason, ReconnectView};
use ocui_core::redact::SecretString;
use ocui_core::settings_model;
use ocui_core::ui_model::{MenuId, QuitChoice};
use ocui_test_support::capture_logs;
use recording::{Recording, TempRepo};

const CODE: &str = "PLANTED-otp-018";
const LABEL: &str = "PLANTED-label-018 code: ";
const WAIT: Duration = Duration::from_secs(10);

/// `front`: what `app_in_front` answers (shared with the test).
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

struct H {
    ctl: Option<Controller>,
    rx: Receiver<UiMsg>,
    creds: Arc<Recording>,
    fake: FakeHelper,
    work: ProfileId,
    handled: Vec<String>,
    front: Arc<AtomicBool>,
    notifier: notifier::RecordingNotifier,
}

fn harness(initial: TunnelState) -> H {
    let fake = FakeHelper::start(Some(initial));
    let mut repo = TempRepo::new();
    // Task 013: a stored pin, so a click or a reconnect connects (no fingerprint probe).
    let work = repo.seed_with(
        "Work",
        "alice",
        "vpn.example.com",
        Some("pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="),
    );
    let profiles = repo.store.list().to_vec();
    let creds = Recording::new();
    let (tx, rx) = mpsc::channel();
    let front = Arc::new(AtomicBool::new(true));
    let notifier = notifier::RecordingNotifier::new(notifier::Mode::Grant);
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
            front: Arc::clone(&front),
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
        totp_clock: std::sync::Arc::new(agent::runtime::totp::SystemTotpClock),
        launcher: launcher::FakeLauncher::new(),
        sso_deadline: std::time::Duration::from_secs(300),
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
        work,
        handled: Vec::new(),
        front,
        notifier,
    };
    h.pump_until(|m| matches!(m, UiMsg::State(_)));
    // The driver's one report on the first state (task 022) comes after it; taking it here keeps
    // the messages each test then waits for in a fixed order.
    h.pump_until(|m| matches!(m, UiMsg::FirstStateTaken { .. }));
    h
}

impl H {
    fn ctl(&mut self) -> &mut Controller {
        self.ctl.as_mut().unwrap()
    }
    fn handle(&mut self, msg: UiMsg) -> Control {
        self.handled.push(format!("{msg:?}"));
        self.ctl().handle(msg, Instant::now(), wall_now())
    }
    fn pump_until(&mut self, pred: impl Fn(&UiMsg) -> bool) -> Control {
        loop {
            let msg = self.rx.recv_timeout(WAIT).expect("no message within 10 s");
            let hit = pred(&msg);
            let c = self.handle(msg);
            if hit {
                return c;
            }
        }
    }
    fn state(&mut self, state: TunnelState) {
        self.fake.publish(&Reply::StateChanged { state });
        self.pump_until(|m| matches!(m, UiMsg::State(_)));
    }
    fn view(&self) -> Option<OtpView> {
        self.ctl.as_ref().unwrap().otp_view(Instant::now())
    }
    fn status(&self) -> String {
        self.ctl.as_ref().unwrap().view(Instant::now()).status
    }
    /// The Helper asks a code for Work: `OtpRequested` (task 019: no TOTP is stored, so its
    /// automatic answer ends `Unavailable(NotFound)` and the dialog opens), then `AwaitingOtp`.
    fn request(&mut self, label: &str) {
        let w = self.work;
        self.fake.publish(&Reply::OtpRequested {
            profile_id: w,
            label: OtpLabel::from_line(label.as_bytes()).unwrap(),
        });
        self.pump_until(|m| matches!(m, UiMsg::OtpRequested { .. }));
        self.pump_until(|m| matches!(m, UiMsg::TotpDone { .. }));
        self.state(TunnelState::AwaitingOtp { profile_id: w });
    }
    fn type_code(&mut self, text: &str) {
        match self.ctl().otp_edit() {
            Some(settings_model::Secret::Edit(b)) => {
                b.clear();
                b.insert_text(text, 0);
            }
            _ => panic!("the field is not editable"),
        }
    }
    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

/// T80 (AC7): `OtpRequested` opens the dialog; `Connect` sends exactly one `ProvideOtp` with the
/// typed code; its `Connecting` reply closes it.
#[test]
fn dialog_on_request_and_send() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.state(TunnelState::Connecting { profile_id: w });
    h.request("Verification code: ");
    assert_eq!(h.ctl().take_otp_wish(), WindowWish::Show);
    let v = h.view().unwrap();
    assert_eq!(v.title, "Code for Work");
    assert_eq!(v.hint, "The server asks: \"Verification code: \"");
    assert_eq!(h.status(), "Waiting for code — Work");
    h.type_code(CODE);
    h.fake
        .script(Script::Reply(Reply::Connecting { profile_id: w }));
    h.handle(UiMsg::Otp(OtpMsg::Connect));
    let frames = h.fake.wait_for("ProvideOtp", 1);
    assert_eq!(
        String::from_utf8(frames[0].raw.clone()).unwrap(),
        format!(r#"{{"type":"ProvideOtp","code":"{CODE}"}}"#)
    );
    h.pump_until(|m| matches!(m, UiMsg::OtpSent(_)));
    assert!(h.view().is_none());
    assert_eq!(h.ctl().take_otp_wish(), WindowWish::Close);
    assert_eq!(h.fake.of_kind("ProvideOtp").len(), 1);
    h.shutdown();
}

/// T82 (AC7, D12): `Cancel` sends one `Disconnect`, no `ProvideOtp`; the menu stays usable.
#[test]
fn cancel_sends_disconnect() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.state(TunnelState::Connecting { profile_id: w });
    h.request("Verification code: ");
    h.handle(UiMsg::Otp(OtpMsg::Cancel));
    h.fake.wait_for("Disconnect", 1);
    assert!(h.view().is_none());
    assert_eq!(h.fake.of_kind("ProvideOtp").len(), 0);
    h.pump_until(|m| matches!(m, UiMsg::DisconnectDone(_)));
    let item = h
        .ctl
        .as_ref()
        .unwrap()
        .view(Instant::now())
        .item(MenuId::Profile(w))
        .map(|(e, _, l)| (e, l.to_owned()));
    assert_eq!(item, Some((true, "Disconnect Work".to_owned())));
    h.shutdown();
}

/// T83 (AC9): the planted code and label are absent from the controller thread's logs, every
/// frame but `ProvideOtp`, and every handled message's `Debug`; the label reaches only the view.
#[test]
fn planted_code_and_label_absent() {
    let logs = capture_logs();
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.state(TunnelState::Connecting { profile_id: w });
    h.request(LABEL);
    assert!(h.view().unwrap().hint.contains("PLANTED-label-018"));
    assert!(!h.status().contains("PLANTED"));
    h.type_code(CODE);
    h.fake
        .script(Script::Reply(Reply::Connecting { profile_id: w }));
    h.handle(UiMsg::Otp(OtpMsg::Connect));
    h.pump_until(|m| matches!(m, UiMsg::OtpSent(_)));
    let text = logs.text();
    assert!(text.contains("otp_prompt_opened"), "{text}");
    assert!(!text.contains(CODE), "{text}");
    assert!(!text.contains("PLANTED-label"), "{text}");
    for f in h.fake.frames() {
        if f.kind != "ProvideOtp" {
            assert!(
                !String::from_utf8_lossy(&f.raw).contains(CODE),
                "{}",
                f.kind
            );
        }
    }
    for m in &h.handled {
        assert!(!m.contains(CODE), "{m}");
        assert!(!m.contains("PLANTED-label"), "{m}");
    }
    h.shutdown();
}

/// T84 (§13 UI thread): with the Helper stalled, `Connect` in the dialog returns at once (the
/// `ProvideOtp` runs on a runtime worker); the frame arrives once the Helper goes on.
#[test]
fn provide_otp_runs_off_the_ui_thread() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.state(TunnelState::Connecting { profile_id: w });
    h.request("Verification code: ");
    h.type_code("123456");
    h.fake.hold();
    let t = Instant::now();
    h.handle(UiMsg::Otp(OtpMsg::Connect));
    assert!(
        t.elapsed() < Duration::from_millis(100),
        "{:?}",
        t.elapsed()
    );
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(h.fake.of_kind("ProvideOtp").len(), 0);
    h.fake.release();
    h.fake.wait_for("ProvideOtp", 1);
    h.pump_until(|m| matches!(m, UiMsg::OtpSent(_)));
    h.shutdown();
}

/// T55 (AC8): a Reconnect policy attempt meeting the code prompt is paused (no next attempt);
/// the dialog's `Cancel` gives up with `OtpNeeded` and sends `Disconnect`.
#[test]
fn policy_attempt_pauses_on_otp_then_cancel_gives_up() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    let pw = Password::parse(SecretString::from("PLANTED-pw-018".to_owned())).unwrap();
    h.creds
        .set(w, &Username::try_from("alice").unwrap(), &pw)
        .unwrap();
    h.state(TunnelState::Connected {
        profile_id: w,
        ip: "10.0.0.1".parse().unwrap(),
        since: wall_now(),
    });
    h.state(TunnelState::Exited {
        profile_id: w,
        reason: ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        },
        at: wall_now(),
        was_connected: true,
    });
    // The attempt (after the first 2 s × jitter delay) sends its `Connect`.
    h.fake.wait_for("Connect", 1);
    h.pump_until(|m| matches!(m, UiMsg::Reconnect(Some(ReconnectView::Attempting { .. }))));
    h.state(TunnelState::Connecting { profile_id: w });
    h.request("Verification code: ");
    // Paused: no second attempt while the code is asked.
    std::thread::sleep(Duration::from_millis(3000));
    assert_eq!(h.fake.of_kind("Connect").len(), 1);
    h.handle(UiMsg::Otp(OtpMsg::Cancel));
    h.fake.wait_for("Disconnect", 1);
    h.pump_until(|m| {
        matches!(
            m,
            UiMsg::Reconnect(Some(ReconnectView::GaveUp {
                reason: GiveUpReason::OtpNeeded,
                ..
            }))
        )
    });
    h.state(TunnelState::Disconnecting {});
    h.state(TunnelState::Idle {});
    assert_eq!(h.status(), "Error: code needed — gave up after 1 attempt");
    h.shutdown();
}

/// Task 018 D15 (015's `OtpRequested` row): the code request posts one `Code needed for <name>`
/// notice (identifier and thread id = the Profile id, empty body, posted on the thread that
/// handles the message) only while the Agent is not the active app; the dialog opens either
/// way; a request for a Profile not in the list posts nothing.
#[test]
fn code_needed_notice_only_when_not_in_front() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.state(TunnelState::Connecting { profile_id: w });
    h.front.store(true, Ordering::SeqCst);
    h.request("Verification code: ");
    assert_eq!(h.ctl().take_otp_wish(), WindowWish::Show);
    assert_eq!(h.notifier.posts(), Vec::new());
    assert_eq!(h.notifier.requests(), 0);

    h.front.store(false, Ordering::SeqCst);
    h.request(LABEL);
    assert_eq!(h.ctl().take_otp_wish(), WindowWish::Show);
    let posts = h.notifier.posts();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].title, "Code needed for Work");
    assert_eq!(posts[0].body, "");
    assert_eq!(posts[0].identifier, w.to_string());
    assert_eq!(posts[0].thread_id, w.to_string());
    assert_eq!(posts[0].thread, std::thread::current().id());
    assert!(!posts[0].title.contains("PLANTED"));

    let stranger = ProfileId::parse("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa9").unwrap();
    h.fake.publish(&Reply::OtpRequested {
        profile_id: stranger,
        label: OtpLabel::from_line(b"Verification code: ").unwrap(),
    });
    // Task 020 (D15): an id not in the list gets the dialog path at once (no automatic answer,
    // no `TotpDone`); its notice renders nothing.
    h.pump_until(|m| matches!(m, UiMsg::OtpRequested { .. }));
    assert_eq!(h.notifier.posts().len(), 1);
    h.shutdown();
}
