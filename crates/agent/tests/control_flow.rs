//! Task 036 T-C1, T-C3, T-C6..T-C10, T-D1 (flow), T-D1d and T-D1f (flow), T-D2..T-D4, T-L1, T-R1, T-S25, T-S26, T-UT1:
//! the controller's `ocui` commands against a fake Helper, a fake credential store and recorded
//! replies, driven message by message on the test thread.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/fake_helper.rs"]
#[allow(dead_code, reason = "shared support module")]
mod fake_helper;
#[path = "support/hotkeys.rs"]
mod hotkeys;
#[path = "support/launcher.rs"]
#[allow(dead_code, reason = "shared support module")]
mod launcher;
#[path = "support/notifier.rs"]
#[allow(dead_code, reason = "shared support module")]
mod notifier;
#[path = "support/wifi.rs"]
#[allow(dead_code, reason = "shared support module")]
mod wifi;

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::control::{ControlReplies, ControlTicket};
use agent::runtime::link::HelperEndpoint;
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop, WindowWish, wall_now};
use fake_helper::{FakeHelper, Script};
use ocui_core::control::{
    ActivateTarget, CliRefusal, ControlCommand, ControlName, ControlReply, HelperLink, StopKind,
    Target, decode_reply,
};
use ocui_core::credentials::{CredentialStore, MemoryCredentialStore, Password, SessionCookie};
use ocui_core::ipc::{ExitReason, OtpLabel, Reply, TunnelState, encode};
use ocui_core::password_prompt::PromptMsg;
use ocui_core::profile::{Fingerprint, Profile, ProfileFields, ProfileId, ProfileInput};
use ocui_core::reconnect::ReconnectView;
use ocui_core::redact::SecretString;
use ocui_core::ui_model::{MenuId, QuitChoice};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const WAIT: Duration = Duration::from_secs(10);

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn profile(i: &str, name: &str, server: &str) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: server.into(),
        username: "u".into(),
        server_fingerprint: Some(PIN.into()),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

fn work() -> Profile {
    profile(P1, "Work", "vpn.example.com")
}

fn home() -> Profile {
    profile(P2, "My VPN", "home.example.net")
}

fn store_with_password() -> Arc<MemoryCredentialStore> {
    let s = MemoryCredentialStore::new();
    for p in [work(), home()] {
        s.set(
            p.id(),
            p.fields().username(),
            &Password::parse(SecretString::from("pw".to_owned())).unwrap(),
        )
        .unwrap();
    }
    Arc::new(s)
}

#[derive(Clone, Default)]
struct FakeDesktop;

impl Desktop for FakeDesktop {
    fn app_in_front(&self) -> bool {
        true
    }
    fn mismatch_alert(&self, _name: &str) -> ocui_core::trust_model::MismatchChoice {
        ocui_core::trust_model::MismatchChoice::Cancel
    }
    fn ask_quit(&self) -> QuitChoice {
        QuitChoice::KeepRunning
    }
    fn open_folder(&self, _dir: &Path) -> bool {
        true
    }
    fn choose_xml_file(&self) -> Option<std::path::PathBuf> {
        None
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

/// The replies the controller sent, in order.
#[derive(Default)]
struct Recorded(Mutex<Vec<(ControlTicket, ControlReply)>>);

impl ControlReplies for Recorded {
    fn send(&self, ticket: ControlTicket, reply: ControlReply) -> bool {
        self.0.lock().unwrap().push((ticket, reply));
        true
    }
}

impl Recorded {
    fn of(&self, t: ControlTicket) -> Vec<ControlReply> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(x, _)| *x == t)
            .map(|(_, r)| r.clone())
            .collect()
    }
}

struct Harness {
    ctl: Option<Controller>,
    rx: Receiver<UiMsg>,
    replies: Arc<Recorded>,
}

fn harness(
    fake: &FakeHelper,
    profiles: Vec<Profile>,
    store: Arc<dyn CredentialStore>,
    default: Option<ProfileId>,
) -> Harness {
    let (tx, rx) = mpsc::channel();
    let mut settings = ocui_core::settings::AppSettings::default();
    if let Some(d) = default {
        settings = settings.with_default(d);
    }
    let mut ctl = Controller::new(ControllerDeps {
        helper: HelperEndpoint::socket(fake.path().to_str().unwrap().parse().unwrap()),
        profiles,
        profiles_unreadable: false,
        store,
        profile_repo: Box::new(agent::runtime::settings_worker::UnavailableRepo),
        app_settings: ocui_core::settings_model::AppSnapshot::of(settings, None),
        settings_repo: Box::new(agent::runtime::settings_worker::UnavailableSettingsRepo(
            std::io::ErrorKind::NotFound,
        )),
        login_item: Arc::new(NoLoginItem),
        desktop: Box::new(FakeDesktop),
        sink: Arc::new(ChanSink(Mutex::new(tx))),
        log_dir: None,
        now: Instant::now(),
        first_event_deadline: Duration::from_secs(5),
        backoff_unit: Duration::from_millis(1),
        clock: agent::runtime::reconnect::SystemClock,
        random: Box::new(agent::runtime::reconnect::StdRandom::new()),
        marker_dir: None,
        monitors: Vec::new(),
        suspend_wait: Duration::from_secs(10),
        notifier: notifier::RecordingNotifier::new(notifier::Mode::Grant).boxed(),
        totp_clock: Arc::new(agent::runtime::totp::SystemTotpClock),
        launcher: launcher::FakeLauncher::new(),
        sso_deadline: Duration::from_secs(300),
        wifi: wifi::none(),
        wifi_timeout: Duration::from_secs(2),
        location: wifi::no_location(),
        history: agent::runtime::history_worker::HistoryDeps::none(),
        hotkeys: hotkeys::FakeHotkeys::new().boxed(),
        helper_setup: None,
    })
    .unwrap();
    let replies = Arc::new(Recorded::default());
    ctl.attach_control(Arc::clone(&replies) as Arc<dyn ControlReplies>);
    Harness {
        ctl: Some(ctl),
        rx,
        replies,
    }
}

impl Harness {
    fn handle(&mut self, msg: UiMsg) -> Control {
        self.ctl
            .as_mut()
            .unwrap()
            .handle(msg, Instant::now(), wall_now())
    }

    fn pump_until(&mut self, pred: impl Fn(&UiMsg) -> bool) {
        loop {
            let msg = self.rx.recv_timeout(WAIT).expect("no worker message");
            let hit = pred(&msg);
            self.handle(msg);
            if hit {
                return;
            }
        }
    }

    fn pump_state(&mut self) {
        self.pump_until(|m| matches!(m, UiMsg::State(_)));
    }

    fn ctl(&mut self) -> &mut Controller {
        self.ctl.as_mut().unwrap()
    }

    fn item_enabled(&mut self, i: &str) -> bool {
        self.ctl()
            .view(Instant::now())
            .item(MenuId::Profile(id(i)))
            .is_some_and(|(e, _, _)| e)
    }

    fn cmd(&mut self, n: u64, c: ControlCommand) -> ControlTicket {
        let t = ControlTicket::new(n);
        self.handle(UiMsg::Control(t, c));
        t
    }

    fn state(&mut self, fake: &FakeHelper, state: TunnelState) {
        fake.publish(&Reply::StateChanged { state });
        self.pump_state();
    }
}

fn name(s: &str) -> ControlName {
    ControlName::try_from(s).unwrap()
}

fn connect_name(s: &str) -> ControlCommand {
    ControlCommand::Connect(Target::Name(name(s)))
}

fn connected(i: &str) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: "10.0.0.2".parse().unwrap(),
        since: wall_now(),
    }
}

/// T-C1: a CLI connect is exactly one user Connect; the final reply waits for `Connected`.
#[test]
fn connect_is_one_user_connect_until_connected() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work(), home()], store_with_password(), None);
    h.pump_state();
    let t = h.cmd(1, connect_name("WORK"));
    assert_eq!(
        h.replies.of(t),
        [ControlReply::Started {
            profile_id: id(P1),
            name: name("Work")
        }]
    );
    assert_eq!(fake.wait_for("Connect", 1).len(), 1);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(&fake, TunnelState::Connecting { profile_id: id(P1) });
    assert_eq!(h.replies.of(t).len(), 1, "no final reply while connecting");
    h.state(&fake, connected(P1));
    assert_eq!(
        h.replies.of(t).last(),
        Some(&ControlReply::Connected {
            profile_id: id(P1),
            name: name("Work"),
            ip: "10.0.0.2".parse().unwrap(),
            already: false,
        })
    );
    h.state(&fake, TunnelState::Idle {});
    assert_eq!(h.replies.of(t).len(), 2, "the watch ended");
    assert_eq!(fake.of_kind("Connect").len(), 1);
}

/// T-C3: an auth failure opens the password prompt; no final reply while it is open; its
/// `Cancel` gives `Failed` with the status line.
#[test]
fn auth_failure_waits_for_the_prompt() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    let t = h.cmd(1, connect_name("work"));
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(&fake, TunnelState::Connecting { profile_id: id(P1) });
    h.state(
        &fake,
        TunnelState::Exited {
            profile_id: id(P1),
            reason: ExitReason::AuthFailed,
            at: wall_now(),
            was_connected: false,
        },
    );
    assert!(
        h.ctl.as_ref().unwrap().prompt_view().is_some(),
        "prompt open"
    );
    assert_eq!(h.replies.of(t).len(), 1, "waits while the prompt is open");
    h.handle(UiMsg::Prompt(PromptMsg::Cancel));
    let last = h.replies.of(t).last().cloned().unwrap();
    let ControlReply::Failed { reason } = last else {
        panic!("{last:?}")
    };
    assert!(
        reason.as_str().starts_with("Error: "),
        "{}",
        reason.as_str()
    );
}

/// T-C6: a client gone mid-watch: the watch ends, the connect goes on.
#[test]
fn control_gone_drops_the_watch_only() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    let t = h.cmd(1, connect_name("work"));
    h.handle(UiMsg::ControlGone(t));
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(&fake, connected(P1));
    assert_eq!(h.replies.of(t).len(), 1, "no reply after ControlGone");
    assert_eq!(fake.of_kind("Connect").len(), 1, "the connect went on");
}

/// T-C7, T-C9, T-C10, T-C8: target resolution and the immediate replies.
#[test]
fn target_resolution_and_immediate_replies() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work(), home()], store_with_password(), None);
    h.pump_state();
    let refused = |r| ControlReply::Refused {
        refusal: r,
        name: None,
    };
    let t = h.cmd(1, ControlCommand::Connect(Target::Default));
    assert_eq!(h.replies.of(t), [refused(CliRefusal::NoDefaultProfile)]);
    let t = h.cmd(2, connect_name("nope"));
    assert_eq!(h.replies.of(t), [refused(CliRefusal::NoSuchProfile)]);
    for (n, s) in [(3, "My  VPN"), (4, "My VPN "), (5, "my vp")] {
        let t = h.cmd(n, connect_name(s));
        assert_eq!(
            h.replies.of(t),
            [refused(CliRefusal::NoSuchProfile)],
            "{s:?}"
        );
    }
    assert!(fake.of_kind("Connect").is_empty());
    let t = h.cmd(6, connect_name("my vpn"));
    assert!(matches!(
        h.replies.of(t).as_slice(),
        [ControlReply::Started { profile_id, .. }] if *profile_id == id(P2)
    ));
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(&fake, connected(P2));
    let t = h.cmd(7, connect_name("My VPN"));
    assert_eq!(
        h.replies.of(t),
        [ControlReply::Connected {
            profile_id: id(P2),
            name: name("My VPN"),
            ip: "10.0.0.2".parse().unwrap(),
            already: true,
        }]
    );
    let t = h.cmd(8, connect_name("work"));
    assert_eq!(
        h.replies.of(t),
        [ControlReply::Refused {
            refusal: CliRefusal::ConnectedToOther,
            name: Some(name("My VPN")),
        }]
    );
    assert_eq!(fake.of_kind("Connect").len(), 1);
}

/// T-C7: the Default Profile.
#[test]
fn default_profile_connects() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(
        &fake,
        vec![work(), home()],
        store_with_password(),
        Some(id(P1)),
    );
    h.pump_state();
    let t = h.cmd(1, ControlCommand::Connect(Target::Default));
    assert!(matches!(
        h.replies.of(t).as_slice(),
        [ControlReply::Started { profile_id, .. }] if *profile_id == id(P1)
    ));
    assert_eq!(fake.wait_for("Connect", 1).len(), 1);
}

/// T-L1: `List` answers at once, sorted, with the Default Profile marked and the link.
#[test]
fn list_reply() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(
        &fake,
        vec![work(), home()],
        store_with_password(),
        Some(id(P1)),
    );
    let t = h.cmd(1, ControlCommand::List);
    let got = h.replies.of(t);
    let [ControlReply::Profiles { profiles, helper }] = got.as_slice() else {
        panic!()
    };
    assert_eq!(*helper, HelperLink::Starting);
    let shown: Vec<(&str, &str, bool)> = profiles
        .iter()
        .map(|p| (p.name.as_str(), p.host.as_str(), p.default))
        .collect();
    assert_eq!(
        shown,
        [
            ("My VPN", "home.example.net", false),
            ("Work", "vpn.example.com", true)
        ]
    );
    h.pump_state();
    let t = h.cmd(2, ControlCommand::List);
    assert!(matches!(
        h.replies.of(t).as_slice(),
        [ControlReply::Profiles {
            helper: HelperLink::Up,
            ..
        }]
    ));
}

/// T-D2, T-D3, T-D4: a CLI disconnect is the user Disconnect (the stored Session cookie is
/// deleted); nothing to stop → `NotConnected`.
#[test]
fn disconnect_is_the_user_disconnect() {
    let fake = FakeHelper::start(Some(connected(P1)));
    let store = store_with_password();
    store
        .set_cookie(id(P1), &SessionCookie::from_bytes(b"cookie-036").unwrap())
        .unwrap();
    let mut h = harness(
        &fake,
        vec![work()],
        Arc::clone(&store) as Arc<dyn CredentialStore>,
        None,
    );
    h.pump_state();
    let t = h.cmd(1, ControlCommand::Disconnect);
    assert_eq!(
        h.replies.of(t),
        [ControlReply::Stopping {
            what: StopKind::Disconnect
        }]
    );
    assert_eq!(fake.wait_for("Disconnect", 1).len(), 1);
    h.pump_until(|m| matches!(m, UiMsg::DisconnectDone(_)));
    h.state(&fake, TunnelState::Idle {});
    assert_eq!(
        h.replies.of(t).last(),
        Some(&ControlReply::Disconnected {
            what: StopKind::Disconnect
        })
    );
    let _ = h.ctl.take().unwrap().shutdown();
    assert!(store.get_cookie(id(P1)).is_err(), "cookie deleted");
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    let t = h.cmd(1, ControlCommand::Disconnect);
    assert_eq!(h.replies.of(t), [ControlReply::NotConnected {}]);
}

/// T-D1 (flow): while the Reconnect policy waits, a CLI disconnect cancels it.
#[test]
fn disconnect_while_reconnecting() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    h.handle(UiMsg::Reconnect(Some(ReconnectView::Waiting {
        profile_id: id(P1),
        attempt: 1,
        until: Instant::now() + Duration::from_secs(30),
    })));
    let t = h.cmd(1, ControlCommand::Disconnect);
    assert_eq!(
        h.replies.of(t),
        [ControlReply::Stopping {
            what: StopKind::ReconnectCancelled
        }]
    );
    h.handle(UiMsg::Reconnect(None));
    assert_eq!(
        h.replies.of(t).last(),
        Some(&ControlReply::Disconnected {
            what: StopKind::ReconnectCancelled
        })
    );
}

/// T-D1h (flow): a first connect waiting at the password prompt: the CLI disconnect closes it.
#[test]
fn disconnect_closes_the_password_prompt() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(
        &fake,
        vec![work()],
        Arc::new(MemoryCredentialStore::new()),
        None,
    );
    h.pump_state();
    let c = h.cmd(1, connect_name("work"));
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    assert!(
        h.ctl.as_ref().unwrap().prompt_view().is_some(),
        "NoPassword opened it"
    );
    assert_eq!(h.replies.of(c).len(), 1, "the connect waits at the prompt");
    let t = h.cmd(2, ControlCommand::Disconnect);
    assert!(h.ctl.as_ref().unwrap().prompt_view().is_none(), "closed");
    assert_eq!(
        h.replies.of(t),
        [
            ControlReply::Stopping {
                what: StopKind::ConnectCancelled
            },
            ControlReply::Disconnected {
                what: StopKind::ConnectCancelled
            }
        ]
    );
    assert_eq!(
        h.replies.of(c).last(),
        Some(&ControlReply::Failed {
            reason: ocui_core::control::ReasonText::lossy("cancelled")
        })
    );
    assert!(fake.of_kind("Connect").is_empty());
}

/// T-D1d (flow, review r1 note): the OTP dialog open (`AwaitingOtp`): the CLI disconnect closes
/// it (`close_user_prompts`' OTP branch), sends the Helper one `Disconnect` and no `ProvideOtp`.
#[test]
fn disconnect_closes_the_otp_dialog() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    let c = h.cmd(1, connect_name("work"));
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(&fake, TunnelState::Connecting { profile_id: id(P1) });
    fake.publish(&Reply::OtpRequested {
        profile_id: id(P1),
        label: OtpLabel::from_line(b"Verification code: ").unwrap(),
    });
    h.pump_until(|m| matches!(m, UiMsg::OtpRequested { .. }));
    h.pump_until(|m| matches!(m, UiMsg::TotpDone { .. }));
    h.state(&fake, TunnelState::AwaitingOtp { profile_id: id(P1) });
    assert!(h.ctl().otp_view(Instant::now()).is_some(), "dialog open");
    assert_eq!(h.ctl().take_otp_wish(), WindowWish::Show);
    let t = h.cmd(2, ControlCommand::Disconnect);
    assert_eq!(
        h.replies.of(t),
        [ControlReply::Stopping {
            what: StopKind::Disconnect
        }]
    );
    assert!(h.ctl().otp_view(Instant::now()).is_none(), "closed");
    assert_eq!(h.ctl().take_otp_wish(), WindowWish::Close);
    assert_eq!(fake.wait_for("Disconnect", 1).len(), 1);
    h.pump_until(|m| matches!(m, UiMsg::DisconnectDone(_)));
    h.state(&fake, TunnelState::Idle {});
    assert_eq!(
        h.replies.of(t).last(),
        Some(&ControlReply::Disconnected {
            what: StopKind::Disconnect
        })
    );
    assert!(fake.of_kind("ProvideOtp").is_empty());
    assert_eq!(
        h.replies.of(c).last(),
        Some(&ControlReply::Failed {
            reason: ocui_core::control::ReasonText::lossy("cancelled")
        })
    );
}

/// T-D1f (flow, review r1 note): the first-use trust dialog open: the CLI disconnect closes it
/// (`close_user_prompts`' trust branch), frees the menu, stores no pin and sends no `Connect`.
#[test]
fn disconnect_closes_the_trust_dialog() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "u".into(),
        server_fingerprint: None,
        ..ProfileInput::default()
    })
    .unwrap();
    let mut h = harness(
        &fake,
        vec![Profile::new(id(P1), fields)],
        store_with_password(),
        None,
    );
    h.pump_state();
    fake.script(Script::Reply(Reply::Fingerprint {
        pin: Fingerprint::try_from(PIN).unwrap(),
    }));
    let c = h.cmd(1, connect_name("work"));
    h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
    assert!(h.ctl().trust_view().is_some(), "dialog open");
    assert_eq!(h.ctl().take_trust_wish(), WindowWish::Show);
    assert!(!h.item_enabled(P1), "frozen while the dialog is open");
    let t = h.cmd(2, ControlCommand::Disconnect);
    assert_eq!(
        h.replies.of(t),
        [
            ControlReply::Stopping {
                what: StopKind::ConnectCancelled
            },
            ControlReply::Disconnected {
                what: StopKind::ConnectCancelled
            }
        ]
    );
    assert_eq!(h.ctl().trust_view(), None);
    assert_eq!(h.ctl().take_trust_wish(), WindowWish::Close);
    assert!(h.item_enabled(P1), "the menu is free again");
    assert_eq!(
        h.replies.of(c).last(),
        Some(&ControlReply::Failed {
            reason: ocui_core::control::ReasonText::lossy("cancelled")
        })
    );
    assert!(fake.of_kind("Connect").is_empty());
    // No pin was kept: the next connect probes again.
    fake.script(Script::Reply(Reply::Fingerprint {
        pin: Fingerprint::try_from(PIN).unwrap(),
    }));
    h.cmd(3, connect_name("work"));
    h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
    assert_eq!(fake.of_kind("ProbeFingerprint").len(), 2);
    assert!(fake.of_kind("Connect").is_empty());
}

/// A reply sink that refuses every reply (a full or gone connection).
struct Refusing;

impl ControlReplies for Refusing {
    fn send(&self, _: ControlTicket, _: ControlReply) -> bool {
        false
    }
}

/// T-UT1: a reply that can't be queued is dropped; the handler returns at once.
#[test]
fn refused_replies_never_block() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.ctl.as_mut().unwrap().attach_control(Arc::new(Refusing));
    h.pump_state();
    let start = Instant::now();
    assert_eq!(
        h.handle(UiMsg::Control(ControlTicket::new(1), ControlCommand::List)),
        Control::Continue
    );
    assert!(start.elapsed() < Duration::from_secs(1));
}

fn frame(body: &[u8]) -> Vec<u8> {
    let mut f = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
    f.extend_from_slice(body);
    f
}

fn read_reply(s: &mut UnixStream) -> Option<ControlReply> {
    let mut hdr = [0u8; 4];
    s.read_exact(&mut hdr).ok()?;
    let mut body = vec![0u8; u32::from_be_bytes(hdr) as usize];
    s.read_exact(&mut body).ok()?;
    decode_reply(&body).ok()
}

/// T-R1: two real overlapping `Connect`s on separate connections, both queued before the
/// controller handles either: exactly one user Connect, the other `AlreadyConnecting`. Also
/// T-S25 / T-S26: the socket the controller bound is removed at shutdown.
#[test]
fn two_overlapping_connects_start_one() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    h.ctl.as_mut().unwrap().start_control_socket(Some(&data));
    let path = data.join("agent.sock");
    assert!(path.exists());
    let clients: Vec<_> = (0..2)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || {
                let mut s = UnixStream::connect(&path).unwrap();
                s.set_read_timeout(Some(WAIT)).unwrap();
                s.write_all(&frame(br#"{"type":"Hello","version":1}"#))
                    .unwrap();
                assert_eq!(read_reply(&mut s), Some(ControlReply::Hello { version: 1 }));
                s.write_all(&frame(br#"{"type":"Connect","profile":{"Name":"work"}}"#))
                    .unwrap();
                read_reply(&mut s).unwrap()
            })
        })
        .collect();
    // The gate: both commands are queued before either is handled.
    let mut queued = Vec::new();
    while queued.len() < 2 {
        match h.rx.recv_timeout(WAIT).unwrap() {
            m @ UiMsg::Control(..) => queued.push(m),
            other => {
                h.handle(other);
            }
        }
    }
    for m in queued {
        h.handle(m);
    }
    let mut first: Vec<ControlReply> = clients.into_iter().map(|c| c.join().unwrap()).collect();
    first.sort_by_key(|r| matches!(r, ControlReply::Refused { .. }));
    assert!(
        matches!(first[0], ControlReply::Started { .. }),
        "{first:?}"
    );
    assert_eq!(
        first[1],
        ControlReply::Refused {
            refusal: CliRefusal::AlreadyConnecting,
            name: None
        }
    );
    assert_eq!(fake.wait_for("Connect", 1).len(), 1);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(fake.of_kind("Connect").len(), 1);
    let _ = h.ctl.take().unwrap().shutdown();
    assert!(!path.exists(), "removed at shutdown");
}

/// T-S25: `Effect::Exit` (Quit with no Tunnel) removes the socket it bound.
#[test]
fn quit_removes_the_socket() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    h.ctl.as_mut().unwrap().start_control_socket(Some(&data));
    assert!(data.join("agent.sock").exists());
    assert_eq!(h.handle(UiMsg::Menu("quit".to_owned())), Control::Exit(0));
    assert!(!data.join("agent.sock").exists());
    let _ = encode(&Reply::Kicked {});
}

/// Task 037 AC1: `Activate { Menu }` sets the menu wish once; no window wish.
#[test]
fn activate_menu_sets_the_menu_wish() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    assert!(!h.ctl().take_menu_wish());
    assert_eq!(
        h.handle(UiMsg::Activate(ActivateTarget::Menu)),
        Control::Continue
    );
    assert_eq!(h.ctl().take_window_wish(), WindowWish::None);
    assert!(h.ctl().take_menu_wish());
    assert!(!h.ctl().take_menu_wish(), "taken once");
}

/// Task 043.01 §13 L5: two `Activate { Menu }` before the item exists keep one wish, taken once;
/// fed to the popover's state table the first opens it and a second (as if taken again) only
/// focuses it, so there is one popover. Sequential on purpose: the winit main loop handles
/// `Activate` and makes the item on one thread, one event at a time.
#[test]
fn two_activates_before_the_item_open_once() {
    use agent::ui::tray::popover_on_wish;
    use ocui_core::popover::{PopoverOutput, PopoverState};
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    for _ in 0..2 {
        h.handle(UiMsg::Activate(ActivateTarget::Menu));
    }
    let now = std::time::Instant::now();
    let mut popover = PopoverState::default();
    let first = h.ctl().take_menu_wish();
    assert!(first);
    assert_eq!(
        popover_on_wish(&mut popover, first, now),
        PopoverOutput::Open
    );
    let second = h.ctl().take_menu_wish();
    assert!(!second, "one wish for both");
    assert_eq!(
        popover_on_wish(&mut popover, second, now),
        PopoverOutput::Nothing
    );
    assert_eq!(
        popover_on_wish(&mut popover, true, now),
        PopoverOutput::Focus
    );
}

/// Task 037 AC2: `Activate { Settings }` opens Settings, and again (already open) asks the tray
/// to focus it; the menu wish stays unset.
#[test]
fn activate_settings_opens_or_focuses_settings() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    h.handle(UiMsg::Activate(ActivateTarget::Settings));
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Show);
    assert!(h.ctl().settings().is_some());
    h.handle(UiMsg::Activate(ActivateTarget::Settings));
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Show);
    assert!(!h.ctl().take_menu_wish());
}

/// Task 037: an `Activate` that reaches the controller as a control command is answered
/// `Activated {}` and handled like `UiMsg::Activate`.
#[test]
fn activate_as_a_command_is_answered() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    let t = h.cmd(1, ControlCommand::Activate(ActivateTarget::Menu));
    assert_eq!(h.replies.of(t), [ControlReply::Activated {}]);
    assert!(h.ctl().take_menu_wish());
}

/// Review r1 F1 sibling: an `Activate` that reaches the controller as a command after a Quit
/// was chosen (here Quit and Keep VPN Running → exit) is refused `Quitting` and changes nothing.
#[test]
fn activate_as_a_command_after_quit_is_refused() {
    let fake = FakeHelper::start(Some(connected(P1)));
    let mut h = harness(&fake, vec![work()], store_with_password(), None);
    h.pump_state();
    assert_eq!(h.handle(UiMsg::Menu("quit".to_owned())), Control::Exit(0));
    for what in [ActivateTarget::Menu, ActivateTarget::Settings] {
        let t = h.cmd(7, ControlCommand::Activate(what));
        assert_eq!(
            h.replies.of(t).last(),
            Some(&ControlReply::Refused {
                refusal: CliRefusal::Quitting,
                name: None
            }),
            "{what:?}"
        );
    }
    assert!(!h.ctl().take_menu_wish());
    assert!(h.ctl().settings().is_none(), "Settings not opened");
}
