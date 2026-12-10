//! G4 (task 051): every Linux stub item of the Agent returns its stub-table value and never
//! panics (one assertion per row; compiled and run in macOS test builds too).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};

use ocui_core::Unsupported;
use ocui_core::credentials::{CredentialError, CredentialStore, Password, SessionCookie, status};
use ocui_core::dock::{DockPresence, Policy};
use ocui_core::helper_setup::{
    CheckedScript, HelperInstaller, InstallOutcome, Refusal, ScriptArgs, ScriptKind, admin_argv,
};
use ocui_core::history::LocalZone;
use ocui_core::hotkey::{HotkeyError, Hotkeys, Shortcut};
use ocui_core::instance::{LockProblem, LockTry};
use ocui_core::ipc::MachServiceName;
use ocui_core::login_item::{AppLocation, LoginItem, LoginItemError};
use ocui_core::notify::{AuthAnswer, Event, Notice, Notifier};
use ocui_core::openconnect::sso::authenticate_args;
use ocui_core::profile::{
    PinnedProfile, Profile, ProfileFields, ProfileId, ProfileInput, ProfileName, SsoProfile,
    Username,
};
use ocui_core::redact::SecretString;
use ocui_core::traffic::{IfError, InterfaceTable};
use ocui_core::trust::{LocationAccess, LocationAuth, SsidRead, WifiInfo};
use ocui_core::trust_model::MismatchChoice;
use ocui_core::ui_model::QuitChoice;
use ocui_core::uninstall::{AppRemover, RemoveError, TrashError, UserDir};

use super::*;
use crate::runtime::helper_client::ClientError;
use crate::runtime::link::Connector;
use crate::runtime::sso::{KillCell, LaunchError, Launcher};
use crate::runtime::system::{MonitorError, SystemSink};
use crate::runtime::{UiMsg, UiSink};
use crate::ui::controller::Desktop;

const UNSUPPORTED_STORE: CredentialError = CredentialError::Other(-4);

struct Count(Mutex<usize>);

impl UiSink for Count {
    fn send(&self, _msg: UiMsg) -> bool {
        *self.0.lock().unwrap() += 1;
        true
    }
}

#[test]
fn entry_points_refuse() {
    assert!(matches!(event_loop(), Err(Unsupported)));
    assert!(main_desktop().is_none());
    assert_eq!(primary_visible_area(), None);
    // A `TrayIcon` needs the main thread and a running loop; the stub's signature is checked here
    // and its body is one `None`.
    let _: fn(&tray_icon::TrayIcon) -> Option<String> = status_item_autosave_name;
    let _: fn(&tray_icon::TrayIcon, tray_icon::Icon) -> tray_icon::Result<()> = set_tray_icon;
    let icon = tray_icon::Icon::from_rgba(vec![0; 4], 1, 1).unwrap();
    let _builder = with_tray_icon(tray_icon::TrayIconBuilder::new(), icon);
    let made = Arc::new(Count(Mutex::new(0)));
    let m = Arc::clone(&made);
    let sink = move || -> Arc<dyn UiSink> {
        *m.0.lock().unwrap() += 1;
        Arc::new(Count(Mutex::new(0)))
    };
    assert!(install_app_handlers(&sink).is_none());
    assert_eq!(*made.0.lock().unwrap(), 0, "sink never called");
    install_hotkey_handler(|| panic!("never pressed"));
    assert!(main_hotkeys().is_none());
    assert_eq!(home_var(), None);
    assert_eq!(app_support_dir(), Err(HomeError));
    assert_eq!(
        HomeError.to_string(),
        "HOME is unset, empty or not an absolute path"
    );
    debug_assert_off_main("anything");
    assert!(control_signature().is_none());
    let tmp = tempfile::tempdir().unwrap();
    let f = std::fs::File::create(tmp.path().join("f")).unwrap();
    assert_eq!(
        peer_audit_token(&f).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    assert!(matches!(
        InstanceLock::acquire(tmp.path()),
        LockTry::Unavailable(LockProblem::NoHome)
    ));
    PlatformAlert.show("text");
    assert!(!uninstall::running_app_translocated());
}

#[test]
fn files_refuse() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("marker");
    std::fs::write(&p, b"x").unwrap();
    assert_eq!(
        files::open_read_nofollow(&p).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    assert_eq!(
        files::open_dir_nonblock(tmp.path()).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    assert!(!files::is_symlink_refusal(&io::Error::from_raw_os_error(
        libc::ELOOP
    )));
}

#[test]
fn window_desktop_dock_hotkeys_refuse() {
    assert_eq!(
        egui_window::WindowError::Unsupported.to_string(),
        "not supported on this OS yet"
    );
    assert_eq!(
        egui_window::appearance_change(&winit::event::WindowEvent::Focused(true)),
        None
    );
    let d = UnsupportedDesktop;
    assert_eq!(d.ask_quit(), QuitChoice::Cancel);
    assert!(!d.open_folder(Path::new("/tmp")));
    assert_eq!(d.mismatch_alert("Work"), MismatchChoice::Cancel);
    assert_eq!(d.choose_xml_file(), None);
    assert!(!d.app_in_front());
    for p in [Policy::Regular, Policy::Accessory] {
        assert!(!NoDock.set(p));
    }
    let mut h = UnsupportedHotkeys;
    let s = Shortcut::parse("ctrl+alt+cmd+KeyV").unwrap();
    assert_eq!(h.register(s), Err(HotkeyError::ManagerFailed));
    assert_eq!(h.unregister(), Err(HotkeyError::ManagerFailed));
    assert_eq!(h.probe(s), Err(HotkeyError::ManagerFailed));
}

#[test]
fn credential_store_refuses_every_call() {
    assert_eq!(status::UNIMPLEMENTED, -4);
    let s = UnsupportedStore;
    let id = ProfileId::new_v4();
    let u = Username::try_from("alice").unwrap();
    let pw = Password::parse(SecretString::from("pw".to_owned())).unwrap();
    let ck = SessionCookie::from_bytes(b"cookie").unwrap();
    let totp = ocui_core::totp::parse_input("JBSWY3DPEHPK3PXP").unwrap();
    assert_eq!(s.get(id, &u).unwrap_err(), UNSUPPORTED_STORE);
    assert_eq!(s.set(id, &u, &pw), Err(UNSUPPORTED_STORE));
    assert_eq!(s.delete(id, &u), Err(UNSUPPORTED_STORE));
    assert_eq!(s.has_password(id, &u), Err(UNSUPPORTED_STORE));
    assert_eq!(s.delete_all_for_profile(id), Err(UNSUPPORTED_STORE));
    assert_eq!(s.delete_all_items(), Err(UNSUPPORTED_STORE));
    assert_eq!(s.get_cookie(id).unwrap_err(), UNSUPPORTED_STORE);
    assert_eq!(s.set_cookie(id, &ck), Err(UNSUPPORTED_STORE));
    assert_eq!(s.delete_cookie(id), Err(UNSUPPORTED_STORE));
    assert_eq!(s.get_totp(id).unwrap_err(), UNSUPPORTED_STORE);
    assert_eq!(s.set_totp(id, &totp), Err(UNSUPPORTED_STORE));
    assert_eq!(s.delete_totp(id), Err(UNSUPPORTED_STORE));
    assert_eq!(s.has_totp(id), Err(UNSUPPORTED_STORE));
    assert_eq!(format!("{s:?}"), "UnsupportedStore");
}

fn sso_args() -> ocui_core::openconnect::sso::AuthArgs {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "https://vpn.example.com".into(),
        username: "u".into(),
        server_fingerprint: Some("pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=".into()),
        auth: Some("sso".into()),
        ..ProfileInput::default()
    })
    .unwrap();
    let p = PinnedProfile::try_from(Profile::new(ProfileId::new_v4(), fields)).unwrap();
    authenticate_args(&SsoProfile::try_from(p).unwrap())
}

#[test]
fn other_ports_refuse() {
    let l = UnsupportedLoginItem;
    assert_eq!(l.status(), 0);
    assert_eq!(l.register(), Err(LoginItemError::Other(-4)));
    assert_eq!(l.unregister(), Err(LoginItemError::Other(-4)));
    l.open_login_items();
    assert_eq!(l.location(), AppLocation::NotBundled);

    let answers = Arc::new(Mutex::new(Vec::new()));
    let a = Arc::clone(&answers);
    NoNotifier.request_authorization(Box::new(move |x| a.lock().unwrap().push(x)));
    assert_eq!(*answers.lock().unwrap(), vec![AuthAnswer::Unavailable]);
    let name = ProfileName::try_from("Work").unwrap();
    NoNotifier.post(&Notice::render(
        &Event::Lost {
            profile_id: ProfileId::new_v4(),
        },
        &name,
    ));

    let cell = KillCell::new();
    assert!(matches!(
        UnsupportedLauncher.launch(&sso_args(), &cell),
        Err(LaunchError::Spawn(io::ErrorKind::Unsupported))
    ));

    for want in [true, false] {
        let r = NoWifi.read(want);
        assert_eq!(r.auth, LocationAuth::Unknown);
        assert_eq!(r.ssid, SsidRead::NotRead);
    }
    NoLocation.request();
    assert!(!NoLocation.open_settings());
    assert_eq!(NoInterfaces.entries(), Err(IfError::Os(libc::ENOSYS)));
    assert_eq!(UtcZone.offset_secs(0), 0);
    assert_eq!(UtcZone.offset_secs(1_700_000_000), 0);

    let i = UnsupportedInstaller;
    assert_eq!(
        i.locate(ScriptKind::Install).unwrap_err(),
        Refusal::NotBundled
    );
    assert_eq!(i.uid(), None);
    let bundle = "/Applications/OpenConnect UI.app";
    let script = CheckedScript::new(
        ScriptKind::Uninstall,
        Path::new(bundle),
        Path::new(&format!("{bundle}/Contents/Resources/helper/uninstall.sh")),
    )
    .unwrap();
    let argv = admin_argv(&script, ScriptArgs::Uninstall).unwrap();
    assert_eq!(i.run(&argv), InstallOutcome::Refused(Refusal::NotBundled));

    for d in [UserDir::AppSupport, UserDir::Logs] {
        assert_eq!(NoRemover.remove_user_dir(d), Err(RemoveError::NoHome));
    }
    assert_eq!(NoRemover.trash_app(), Err(TrashError::NotBundled));
}

#[test]
fn monitors_refuse_and_keep_their_names() {
    let a = adapters();
    let names: Vec<&str> = a.monitors.iter().map(|m| m.name()).collect();
    assert_eq!(names, ["power", "network", "wifi"]);
    for m in &a.monitors {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        assert!(matches!(
            m.start(SystemSink::new(tx)),
            Err(MonitorError::Refused)
        ));
    }
    assert_eq!(a.store.delete_all_items(), Err(UNSUPPORTED_STORE));
    assert_eq!(a.login_item.status(), 0);
    assert!(!a.translocated);
    assert_eq!(a.installer.uid(), None);
    assert_eq!(a.zone.offset_secs(0), 0);
    assert!(a.table.entries().is_err());
    assert!(!a.location.open_settings());
    assert_eq!(a.wifi.read(true).ssid, SsidRead::NotRead);
    let cell = KillCell::new();
    assert!(a.launcher.launch(&sso_args(), &cell).is_err());
    a.notifier.post(&Notice::render(
        &Event::Lost {
            profile_id: ProfileId::new_v4(),
        },
        &ProfileName::try_from("Work").unwrap(),
    ));
    let u = uninstall_adapters();
    assert!(u.store.is_none());
    assert_eq!(u.remover.trash_app(), Err(TrashError::NotBundled));
    assert_eq!(u.login_item.location(), AppLocation::NotBundled);
}

#[test]
fn helper_link_opens_nothing() {
    let c = xpc::XpcConnector::new(MachServiceName::production(), true);
    assert!(matches!(
        c.open(),
        Err(ClientError::Io(io::ErrorKind::Unsupported))
    ));
    assert_eq!(c.name(), MachServiceName::production().to_string());
}
