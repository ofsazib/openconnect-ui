//! Task 032 T35: the Settings window's kill-switch checkboxes on the state model.

use super::*;
use crate::profile::ProfileFields;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn work(kill_switch: bool, allow_lan: bool) -> Vec<Profile> {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "alice".into(),
        kill_switch,
        allow_lan,
        ..ProfileInput::default()
    })
    .unwrap();
    vec![Profile::new(id(P1), fields)]
}

fn opened(kill_switch: bool, allow_lan: bool) -> SettingsState {
    let list = work(kill_switch, allow_lan);
    let (mut s, _) = SettingsState::new(list.clone(), None);
    let result = |outcome| {
        SettingsMsg::Worker(JobResult {
            list: list.clone(),
            read_only: None,
            outcome,
        })
    };
    s.update(result(Outcome::Loaded));
    s.update(result(Outcome::Status {
        id: id(P1),
        status: PasswordStatus::NotStored,
        totp: TotpStatus::NotStored,
    }));
    assert!(!s.is_busy());
    s
}

fn save_input(s: &mut SettingsState) -> ProfileInput {
    let jobs: Vec<Job> = s
        .update(SettingsMsg::Save)
        .into_iter()
        .filter_map(|e| match e {
            SettingsEffect::Run(j) => Some(*j),
            _ => None,
        })
        .collect();
    match jobs.as_slice() {
        [Job::Save { input, .. }] => input.clone(),
        other => panic!("{other:?}"),
    }
}

/// T35: the form shows the Profile's flags; the messages set them and the dirty flag; Save
/// writes both; Revert restores them; `Allow local network` is enabled only with the kill
/// switch checked (its value is kept while the switch is off).
#[test]
fn kill_switch_toggles() {
    let mut s = opened(false, false);
    let v = s.view();
    assert!(!v.kill_switch && !v.allow_lan);
    assert!(v.kill_switch_enabled);
    assert!(!v.allow_lan_enabled, "disabled while the switch is off");
    assert!(!s.is_dirty());

    s.update(SettingsMsg::SetKillSwitch(true));
    assert!(s.is_dirty());
    assert!(s.view().allow_lan_enabled);
    s.update(SettingsMsg::SetAllowLan(true));
    let v = s.view();
    assert!(v.kill_switch && v.allow_lan);
    let input = save_input(&mut s);
    assert!(input.kill_switch && input.allow_lan);

    let mut s = opened(true, true);
    let v = s.view();
    assert!(v.kill_switch && v.allow_lan && v.allow_lan_enabled);
    s.update(SettingsMsg::SetKillSwitch(false));
    let v = s.view();
    assert!(!v.kill_switch && v.allow_lan, "allow_lan kept");
    assert!(!v.allow_lan_enabled);
    let input = save_input(&mut s);
    assert!(!input.kill_switch && input.allow_lan);

    let mut s = opened(true, false);
    s.update(SettingsMsg::SetKillSwitch(false));
    s.update(SettingsMsg::SetAllowLan(true));
    assert!(s.is_dirty());
    s.update(SettingsMsg::Revert);
    let f = &s.form().fields;
    assert!(f.kill_switch && !f.allow_lan);
    assert!(!s.is_dirty());
}

/// T35: the checkboxes are ignored while the fields are disabled (a Save job runs).
#[test]
fn kill_switch_toggles_ignored_while_fields_disabled() {
    let mut s = opened(false, false);
    s.update(SettingsMsg::SetKillSwitch(true));
    let _ = save_input(&mut s);
    assert!(s.is_busy());
    assert!(!s.view().kill_switch_enabled);
    s.update(SettingsMsg::SetKillSwitch(false));
    s.update(SettingsMsg::SetAllowLan(true));
    let f = &s.form().fields;
    assert!(f.kill_switch && !f.allow_lan);
}

/// T35 (merge with task 027): each modal filter × each kill-switch message. Every filter refuses
/// both, like the other Profile edits; the import sheet open, a toggle leaves the form unchanged.
#[test]
fn kill_switch_toggles_refused_by_every_filter() {
    for msg in [
        SettingsMsg::SetKillSwitch(true),
        SettingsMsg::SetAllowLan(true),
    ] {
        assert!(!busy_passes(&msg), "busy × {msg:?}");
        assert!(!read_only_passes(&msg), "read-only × {msg:?}");
        assert!(!prompt_passes(&msg), "prompt × {msg:?}");
        assert!(!sheet_passes(&msg), "sheet × {msg:?}");
        assert!(!confirm_passes(&msg), "confirm × {msg:?}");
    }
    let mut s = opened(false, false);
    let _ = s.update(SettingsMsg::OpenImport);
    assert!(s.view().sheet.is_some());
    assert!(s.update(SettingsMsg::SetKillSwitch(true)).is_empty());
    let f = &s.form().fields;
    assert!(!f.kill_switch && !f.allow_lan);
}
