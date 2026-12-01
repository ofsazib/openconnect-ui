//! Task 023 T3, T30, T31, T40: the Settings window's Trusted networks section.

use super::trusted::{CurrentSsidError, TrustedMsg, TrustedSection, TrustedView};
use super::*;
use crate::settings::{AppSettings, SettingsLoadError};
use crate::trust::{LocationAuth, MAX_TRUSTED, Ssid, TrustedList};

fn ssid(t: &str) -> Ssid {
    Ssid::parse(t).unwrap()
}

fn snapshot(names: &[&str], flag: bool) -> AppSnapshot {
    AppSnapshot::of(
        AppSettings::default()
            .with_trusted(TrustedList::new(names.iter().map(|n| ssid(n)).collect()).unwrap())
            .with_disconnect_on_trusted(flag),
        None,
    )
}

fn section(names: &[&str], auth: Option<LocationAuth>) -> TrustedSection {
    let mut s = TrustedSection::default();
    s.on_snapshot(snapshot(names, false));
    if let Some(a) = auth {
        s.on_location(a);
    }
    s
}

fn kinds(fx: &[SettingsEffect]) -> Vec<&'static str> {
    fx.iter()
        .map(|e| match e {
            SettingsEffect::RequestLocation => "request",
            SettingsEffect::ReadCurrentSsid => "read",
            SettingsEffect::OpenPrivacySettings => "privacy",
            SettingsEffect::App(AppJob::AddTrusted { .. }) => "add",
            SettingsEffect::App(AppJob::RemoveTrusted { .. }) => "remove",
            SettingsEffect::App(AppJob::SetDisconnectOnTrusted { .. }) => "flag",
            _ => "other",
        })
        .collect()
}

fn typed(s: &mut TrustedSection, text: &str) -> Vec<SettingsEffect> {
    s.update(TrustedMsg::Edit(text.to_owned()));
    s.update(TrustedMsg::Add)
}

fn answer(s: &mut TrustedSection, fx: &[SettingsEffect], error: Option<AppJobError>) {
    let seq = fx
        .iter()
        .find_map(|e| match e {
            SettingsEffect::App(j) => Some(j.seq()),
            _ => None,
        })
        .unwrap();
    let mut snap = snapshot(&[], false);
    snap.answered = Some(seq);
    snap.error = error;
    s.on_snapshot(snap);
}

/// T3 (G7): `RequestLocation` only from the first `+` and from `Add current network`, while
/// the authorization is `NotDetermined` or not yet known.
#[test]
fn request_sources() {
    for auth in [None, Some(LocationAuth::NotDetermined)] {
        let mut s = section(&[], auth);
        assert_eq!(kinds(&typed(&mut s, "Home")), ["request", "add"]);
        let mut s = section(&["Home"], auth);
        assert_eq!(kinds(&typed(&mut s, "Office")), ["add"]);
        let mut s = section(&["Home"], auth);
        assert_eq!(
            kinds(&s.update(TrustedMsg::AddCurrent)),
            ["request", "read"]
        );
    }
    let mut s = section(&[], Some(LocationAuth::Authorized));
    assert_eq!(kinds(&typed(&mut s, "Home")), ["add"]);
    let mut s = section(&[], Some(LocationAuth::Authorized));
    assert_eq!(kinds(&s.update(TrustedMsg::AddCurrent)), ["read"]);
    // A refused first add asks nothing.
    let mut s = section(&[], None);
    assert!(typed(&mut s, "").is_empty());
    // The other messages never ask.
    let mut s = section(&["Home"], None);
    for msg in [
        TrustedMsg::Select(0),
        TrustedMsg::Remove,
        TrustedMsg::SetDisconnect(true),
        TrustedMsg::OpenPrivacy,
    ] {
        assert!(!kinds(&s.update(msg)).contains(&"request"));
    }
}

fn view_of(names: &[&str], auth: Option<LocationAuth>) -> TrustedView {
    section(names, auth).view()
}

/// T30: each row of the section table.
#[test]
fn section_table() {
    // No snapshot yet: all disabled.
    let v = TrustedSection::default().view();
    assert!(!v.rows_enabled && !v.add && !v.add_current && !v.remove && !v.checkbox);
    // Read-only settings.toml.
    let mut s = TrustedSection::default();
    s.on_snapshot(AppSnapshot::of(
        AppSettings::default(),
        Some(SettingsLoadError::Syntax),
    ));
    let v = s.view();
    assert!(!v.rows_enabled && !v.add && !v.add_current && !v.remove && !v.checkbox);
    // A job of its own in flight.
    let mut s = section(&[], Some(LocationAuth::Authorized));
    let fx = typed(&mut s, "Home");
    let v = s.view();
    assert!(!v.add && !v.add_current && !v.checkbox && !v.rows_enabled);
    answer(&mut s, &fx, None);
    assert!(s.view().add);
    // Denied / Restricted / Unknown: the note, greyed, checkbox enabled.
    for auth in [
        LocationAuth::Denied,
        LocationAuth::Restricted,
        LocationAuth::Unknown,
    ] {
        let mut s = section(&["Home"], Some(auth));
        s.update(TrustedMsg::Select(0));
        let v = s.view();
        assert_eq!(v.note, Some(text::LOCATION_NOTE), "{auth:?}");
        assert!(!v.rows_enabled && !v.add && !v.add_current && !v.remove);
        assert!(v.checkbox);
        assert_eq!(v.rows, ["Home"]);
        assert_eq!(kinds(&s.update(TrustedMsg::OpenPrivacy)), ["privacy"]);
    }
    // NotDetermined and Authorized: no note, open.
    for auth in [
        None,
        Some(LocationAuth::NotDetermined),
        Some(LocationAuth::Authorized),
    ] {
        let v = view_of(&["Home"], auth);
        assert_eq!(v.note, None);
        assert!(v.rows_enabled && v.add && v.add_current && v.checkbox);
        assert!(!v.remove);
        assert!(
            section(&[], auth)
                .update(TrustedMsg::OpenPrivacy)
                .is_empty()
        );
    }
    // A selection enables Remove; Remove sends the selected name.
    let mut s = section(&["A", "B"], Some(LocationAuth::Authorized));
    s.update(TrustedMsg::Select(1));
    assert!(s.view().remove);
    assert_eq!(s.view().selected, Some(1));
    let fx = s.update(TrustedMsg::Remove);
    assert!(
        matches!(fx.as_slice(), [SettingsEffect::App(AppJob::RemoveTrusted { ssid: x, .. })] if *x == ssid("B"))
    );
    // Select past the list is ignored.
    let mut s = section(&["A"], Some(LocationAuth::Authorized));
    s.update(TrustedMsg::Select(1));
    assert_eq!(s.view().selected, None);
    // 50 rows: + disabled with the tooltip, Edit and Add ignored.
    let names: Vec<String> = (0..MAX_TRUSTED).map(|i| format!("n{i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut s = section(&refs, Some(LocationAuth::Authorized));
    let v = s.view();
    assert!(!v.add);
    assert_eq!(v.add_tooltip, Some("At most 50 trusted networks"));
    assert!(typed(&mut s, "n50").is_empty());
    let v = view_of(&refs[..49], Some(LocationAuth::Authorized));
    assert!(v.add);
    assert_eq!(v.add_tooltip, None);
    // The checkbox sends its job only for a change.
    let mut s = section(&[], Some(LocationAuth::Denied));
    assert!(s.update(TrustedMsg::SetDisconnect(false)).is_empty());
    assert_eq!(kinds(&s.update(TrustedMsg::SetDisconnect(true))), ["flag"]);
    let mut s = TrustedSection::default();
    s.on_snapshot(snapshot(&[], true));
    assert!(s.view().checked);
}

/// T31: each refused typed name gets its exact error and makes no job.
#[test]
fn add_refusals() {
    let fifty: Vec<String> = (0..MAX_TRUSTED).map(|i| format!("n{i}")).collect();
    for (list, input, want) in [
        (vec![], String::new(), "Enter a network name"),
        (vec![], "a".repeat(33), "A network name is at most 32 bytes"),
        (
            vec![],
            "a\u{7}".to_owned(),
            "A network name can't contain control characters",
        ),
        (
            vec!["Home"],
            "Home".to_owned(),
            "This network is already in the list",
        ),
    ] {
        let mut s = section(&list, Some(LocationAuth::Authorized));
        assert!(typed(&mut s, &input).is_empty(), "{input:?}");
        assert_eq!(s.view().error.as_deref(), Some(want));
        assert_eq!(s.view().input, input);
        // Editing clears the error.
        s.update(TrustedMsg::Edit("x".to_owned()));
        assert_eq!(s.view().error, None);
    }
    // The worker's refusals of a job are shown too.
    for (error, want) in [
        (
            AppJobError::Duplicate,
            "This network is already in the list",
        ),
        (AppJobError::ListFull, "At most 50 trusted networks"),
    ] {
        let mut s = section(&[], Some(LocationAuth::Authorized));
        let fx = typed(&mut s, "Home");
        assert_eq!(s.view().input, "");
        answer(&mut s, &fx, Some(error));
        assert_eq!(s.view().error.as_deref(), Some(want));
    }
    // The 50th add works; the 51st is refused (the button is disabled at 50).
    let refs: Vec<&str> = fifty[..49].iter().map(String::as_str).collect();
    let mut s = section(&refs, Some(LocationAuth::Authorized));
    assert_eq!(kinds(&typed(&mut s, "n49")), ["add"]);
}

/// T40: each `Add current network` answer.
#[test]
fn current_ssid_outcomes() {
    for (err, want) in [
        (CurrentSsidError::NotAuthorized, text::ALLOW_LOCATION),
        (CurrentSsidError::NoSsid, text::NOT_ON_WIFI),
        (CurrentSsidError::Failed, text::NOT_ON_WIFI),
    ] {
        let mut s = section(&[], Some(LocationAuth::Authorized));
        assert!(s.on_current(Err(err)).is_empty());
        assert_eq!(s.view().error.as_deref(), Some(want));
    }
    assert_eq!(
        text::ALLOW_LOCATION,
        "Allow Location access to add the current network"
    );
    assert_eq!(text::NOT_ON_WIFI, "Not connected to a Wi-Fi network");
    let mut s = section(&["Home"], Some(LocationAuth::Authorized));
    assert!(s.on_current(Ok(ssid("Home"))).is_empty());
    assert_eq!(
        s.view().error.as_deref(),
        Some("This network is already in the list")
    );
    let names: Vec<String> = (0..MAX_TRUSTED).map(|i| format!("n{i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut s = section(&refs, Some(LocationAuth::Authorized));
    assert!(s.on_current(Ok(ssid("new"))).is_empty());
    assert_eq!(
        s.view().error.as_deref(),
        Some("At most 50 trusted networks")
    );
    let mut s = section(&[], Some(LocationAuth::Authorized));
    assert!(matches!(
        s.on_current(Ok(ssid("Home"))).as_slice(),
        [SettingsEffect::App(AppJob::AddTrusted { ssid: x, .. })] if *x == ssid("Home")
    ));
    // Greyed: ignored.
    let mut s = section(&[], Some(LocationAuth::Denied));
    assert!(s.on_current(Ok(ssid("Home"))).is_empty());
}

/// The window passes the section's messages through its filters (module docs).
#[test]
fn window_routes_trusted_messages() {
    let (mut st, _) = SettingsState::new(Vec::new(), None);
    st.update(SettingsMsg::App(Box::new(snapshot(&[], false))));
    st.update(SettingsMsg::Location(LocationAuth::Authorized));
    let fx = st.update(SettingsMsg::Trusted(TrustedMsg::AddCurrent));
    assert!(matches!(fx.as_slice(), [SettingsEffect::ReadCurrentSsid]));
    let fx = st.update(SettingsMsg::CurrentSsid(Ok(ssid("Home"))));
    assert!(matches!(
        fx.as_slice(),
        [SettingsEffect::App(AppJob::AddTrusted { .. })]
    ));
    assert!(!st.view().trusted.add);
    let planted = "PlantedHomeNet-7f3a";
    let msg = TrustedMsg::Edit(planted.to_owned());
    assert!(!format!("{msg:?}").contains(planted));
    let mut s = section(&[planted], None);
    s.update(TrustedMsg::Edit(planted.to_owned()));
    assert!(!format!("{s:?}").contains(planted));
    assert!(!format!("{:?}", s.view()).contains(planted));
}
