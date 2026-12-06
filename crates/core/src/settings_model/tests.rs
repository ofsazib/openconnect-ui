//! Task 011 T01–T25: the Settings view model, driven message by message.

use secrecy::ExposeSecret as _;

use super::*;
use crate::credentials::{CredentialError, PasswordRule};
use crate::profile::test_shapes::refused_field_shapes;
use crate::profile::{Field, FieldError, ProfileFields, Protocol, Reason};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const P3: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa3";
const PW: &str = "PLANTED-pw-011";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn profile(i: &str, name: &str, user: &str) -> Profile {
    profile_with(i, name, user, None)
}

fn profile_with(i: &str, name: &str, user: &str, pin: Option<&str>) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        username: user.into(),
        server_fingerprint: pin.map(str::to_owned),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

fn work() -> Vec<Profile> {
    vec![profile(P1, "Work", "alice"), profile(P2, "Home", "bob")]
}

fn result(list: Vec<Profile>, outcome: Outcome) -> SettingsMsg {
    SettingsMsg::Worker(JobResult {
        list,
        read_only: None,
        outcome,
    })
}

/// The jobs of `effects` (panics on `CloseWindow`; `FocusWindow` is left out: task 046's
/// `dock_tests` assert it).
fn jobs(effects: Vec<SettingsEffect>) -> Vec<Job> {
    effects
        .into_iter()
        .filter(|e| !matches!(e, SettingsEffect::FocusWindow))
        .map(|e| match e {
            SettingsEffect::Run(j) => *j,
            SettingsEffect::CloseWindow => panic!("unexpected CloseWindow"),
            SettingsEffect::FocusWindow => unreachable!("filtered out"),
            SettingsEffect::ChooseFile => panic!("unexpected ChooseFile"),
            SettingsEffect::LoginItem(r) => panic!("unexpected login-item request {r:?}"),
            SettingsEffect::History(r) => panic!("unexpected history request {r:?}"),
            SettingsEffect::App(j) => panic!("unexpected app job {j:?}"),
            e @ (SettingsEffect::RequestLocation
            | SettingsEffect::ReadCurrentSsid
            | SettingsEffect::OpenPrivacySettings
            | SettingsEffect::TryHotkey(_)) => panic!("unexpected {e:?}"),
        })
        .collect()
}

/// `new`'s effects without its login-item `Read` (task 021 T13 checks that one).
fn store_effects_of_new(effects: Vec<SettingsEffect>) -> Vec<SettingsEffect> {
    effects
        .into_iter()
        .filter(|e| {
            !matches!(
                e,
                SettingsEffect::LoginItem(crate::login_item::LoginItemRequest {
                    job: crate::login_item::LoginItemJob::Read,
                    ..
                })
            )
        })
        .collect()
}

fn one_job(effects: Vec<SettingsEffect>) -> Job {
    let mut j = jobs(effects);
    assert_eq!(j.len(), 1, "{j:?}");
    j.remove(0)
}

fn is_close(effects: &[SettingsEffect]) -> bool {
    matches!(effects, [SettingsEffect::CloseWindow])
}

/// A state over `list`, loaded, with `select` selected and its status answered.
fn opened(list: &[Profile], select: &str, status: PasswordStatus) -> SettingsState {
    let (mut s, fx) = SettingsState::new(list.to_vec(), None);
    let fx = store_effects_of_new(fx);
    assert!(matches!(jobs(fx).as_slice(), [Job::Load]));
    let fx = s.update(result(list.to_vec(), Outcome::Loaded));
    let first = one_job(fx);
    assert!(matches!(first, Job::Status { .. }), "{first:?}");
    if select != first_id(&first) {
        s.update(result(
            list.to_vec(),
            Outcome::Status {
                totp: crate::settings_model::TotpStatus::NotStored,
                id: id(&first_id(&first)),
                status: PasswordStatus::NotStored,
            },
        ));
        let j = one_job(s.update(SettingsMsg::Select(id(select))));
        assert!(matches!(j, Job::Status { .. }));
    }
    s.update(result(
        list.to_vec(),
        Outcome::Status {
            totp: crate::settings_model::TotpStatus::NotStored,
            id: id(select),
            status,
        },
    ));
    assert!(!s.is_busy());
    s
}

fn first_id(job: &Job) -> String {
    match job {
        Job::Status { id, .. } => id.to_string(),
        other => panic!("{other:?}"),
    }
}

fn save_job(s: &mut SettingsState) -> (SaveTarget, ProfileInput, KeychainPlan) {
    match one_job(s.update(SettingsMsg::Save)) {
        Job::Save {
            target,
            input,
            keychain,
            ..
        } => (target, input, keychain),
        other => panic!("{other:?}"),
    }
}

/// Types into the password field as the window does (through [`SettingsState::edit`]).
fn type_password(s: &mut SettingsState, text: &str) {
    let Secret::Edit(b) = s.edit().password else {
        panic!("the password field is not editable")
    };
    b.clear();
    b.insert_text(text, 0);
}

/// A text field as the window edits it (through [`SettingsState::edit`]).
fn text_mut(t: Text<'_>) -> &mut String {
    match t {
        Text::Edit(b) => b,
        Text::Show(_) => panic!("the field is not editable"),
    }
}

fn fill_new(s: &mut SettingsState) {
    *text_mut(s.edit().server) = "vpn.example.org".into();
    *text_mut(s.edit().username) = "carol".into();
}

/// Every text field and the password are [`Text::Show`] / [`Secret::Show`] (no in-place edit).
fn assert_no_edit(s: &mut SettingsState) {
    let e = s.edit();
    for (i, t) in [
        e.name,
        e.server,
        e.username,
        e.auth_group,
        e.reconnect_timeout,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(matches!(t, Text::Show(_)), "text field {i} editable");
    }
    assert!(matches!(e.password, Secret::Show(_)), "password editable");
}

/// T01: `+` adds a draft with defaults and selects it; nothing is saved until Save.
#[test]
fn add_defaults_and_selects() {
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    assert!(s.update(SettingsMsg::Add).is_empty());
    let v = s.view();
    assert_eq!(v.selected, Some(Selected::New));
    assert_eq!(s.form().fields.name, "New Profile");
    assert_eq!(s.form().fields.protocol, Protocol::Anyconnect);
    assert!(!v.save, "an untouched draft has nothing to save");
    assert!(!v.forget && !v.duplicate && !v.delete);

    let list = vec![profile(P1, "new profile", "u")];
    let mut s = opened(&list, P1, PasswordStatus::NotStored);
    s.update(SettingsMsg::Add);
    assert_eq!(s.form().fields.name, "New Profile 2");

    let list = vec![
        profile(P1, "New Profile", "u"),
        profile(P2, "NEW PROFILE 2", "u"),
    ];
    let mut s = opened(&list, P1, PasswordStatus::NotStored);
    s.update(SettingsMsg::Add);
    assert_eq!(s.form().fields.name, "New Profile 3");
}

/// T02: a valid new Profile gives exactly one Save job; a second Save while busy gives none.
#[test]
fn save_valid_new_emits_one_job() {
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    s.update(SettingsMsg::Add);
    fill_new(&mut s);
    let (target, input, plan) = save_job(&mut s);
    assert_eq!(target, SaveTarget::New);
    assert_eq!(
        input,
        ProfileInput {
            name: "New Profile".into(),
            server_url: "vpn.example.org".into(),
            protocol: Some("anyconnect".into()),
            username: "carol".into(),
            auth_group: None,
            reconnect_timeout_secs: None,
            server_fingerprint: None,
            auth: Some("password".into()),
            routing: crate::profile::RoutingInput {
                mode: Some("server".into()),
                ..Default::default()
            },
            dns: crate::profile::DnsInput {
                mode: Some("server".into()),
                ..Default::default()
            },
            allow_lan: false,
            kill_switch: false,
        }
    );
    assert_eq!(plan.kind(), PlanKind::Keep);
    assert!(s.is_busy());
    assert!(s.update(SettingsMsg::Save).is_empty());
}

/// Sets one text field of the form.
fn set_field(s: &mut SettingsState, field: FormField, value: &str) {
    let f = s.edit();
    let t = match field {
        FormField::Name => f.name,
        FormField::Server => f.server,
        FormField::Username => f.username,
        FormField::AuthGroup => f.auth_group,
        FormField::ReconnectTimeout => f.reconnect_timeout,
        FormField::Protocol
        | FormField::Password
        | FormField::Totp
        | FormField::IncludeList
        | FormField::ExtraList
        | FormField::Include(_)
        | FormField::Extra(_)
        | FormField::DnsServerList
        | FormField::SearchDomainList
        | FormField::DnsServer(_)
        | FormField::SearchDomain(_) => panic!("not a text field"),
    };
    *text_mut(t) = value.into();
}

/// T03 (Guard 1): each 001 refused shape typed into its field writes nothing and shows that
/// field's text; the boundaries are accepted.
#[test]
fn refused_shapes_write_nothing() {
    let mut rows: Vec<(FormField, String, Reason)> = Vec::new();
    for (field, value, reason) in refused_field_shapes() {
        // `protocol` comes from a drop-down of `Protocol::ALL` and the fingerprint is read-only:
        // neither can be typed.
        if let Some(
            f @ (FormField::Name | FormField::Server | FormField::Username | FormField::AuthGroup),
        ) = FormField::of(field)
        {
            rows.push((f, value, reason));
        }
    }
    rows.extend([
        (FormField::Name, "n".repeat(65), Reason::TooLong),
        (FormField::Name, String::new(), Reason::Empty),
        (FormField::Username, "u".repeat(257), Reason::TooLong),
        (FormField::AuthGroup, "g".repeat(129), Reason::TooLong),
        (FormField::ReconnectTimeout, "9".into(), Reason::OutOfRange),
        (
            FormField::ReconnectTimeout,
            "3601".into(),
            Reason::OutOfRange,
        ),
        (FormField::ReconnectTimeout, "-5".into(), Reason::OutOfRange),
        (FormField::ReconnectTimeout, "abc".into(), Reason::BadFormat),
        (FormField::ReconnectTimeout, "1.5".into(), Reason::BadFormat),
        (FormField::ReconnectTimeout, " 30".into(), Reason::BadFormat),
        // A shape no 001 table lists, defined here: refused by 001's own constructor.
        (
            FormField::Server,
            "zz-test-011-host\u{7}".into(),
            Reason::ControlChar,
        ),
    ]);
    assert!(rows.len() > 60, "{}", rows.len());
    for (field, value, reason) in rows {
        let mut s = opened(&work(), P1, PasswordStatus::NotStored);
        set_field(&mut s, field, &value);
        assert!(
            s.update(SettingsMsg::Save).is_empty(),
            "{field:?} {value:?}"
        );
        assert!(!s.is_busy());
        assert_eq!(
            s.view().errors,
            [(field, text::field_text(field, reason))],
            "{field:?} {value:?}"
        );
    }
    for (field, value) in [
        (FormField::Name, "n".repeat(64)),
        (FormField::Username, "u".repeat(256)),
        (FormField::AuthGroup, "g".repeat(128)),
        (FormField::ReconnectTimeout, "10".into()),
        (FormField::ReconnectTimeout, "3600".into()),
    ] {
        let mut s = opened(&work(), P1, PasswordStatus::NotStored);
        set_field(&mut s, field, &value);
        let _ = save_job(&mut s);
    }
}

/// T04: every failing field shows its own message.
#[test]
fn every_failing_field_shown() {
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Name, "");
    set_field(&mut s, FormField::Server, "");
    assert!(s.update(SettingsMsg::Save).is_empty());
    let v = s.view();
    assert_eq!(
        v.errors,
        [
            (FormField::Name, "Required"),
            (FormField::Server, "Enter a server")
        ]
    );
    assert_eq!(v.error(FormField::Server), Some("Enter a server"));
}

/// T05: a case-only duplicate name refused by the store shows under Name.
#[test]
fn name_not_unique_text() {
    let mut s = opened(&work(), P2, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Name, "WORK");
    let _ = save_job(&mut s);
    s.update(result(
        work(),
        Outcome::SaveRefused(StoreError::Invalid(FieldError::new(
            Field::Name,
            Reason::NotUnique,
        ))),
    ));
    assert_eq!(
        s.view().errors,
        [(FormField::Name, "Another Profile has this name")]
    );
    assert!(s.is_dirty());
    assert!(!s.is_busy());
}

/// T06: Duplicate asks the worker for a copy and selects it.
#[test]
fn duplicate_selects_copy() {
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    assert!(matches!(one_job(s.update(SettingsMsg::Duplicate)), Job::Duplicate(p) if p == id(P1)));
    let mut list = work();
    list.push(profile(P3, "Work copy", "alice"));
    let j = one_job(s.update(result(list, Outcome::Duplicated(id(P3)))));
    assert!(matches!(j, Job::Status { id: p, .. } if p == id(P3)));
    assert_eq!(s.view().selected, Some(Selected::Existing(id(P3))));
}

/// T07: Delete asks first; Cancel does nothing; Confirm runs Delete; the active Profile can't
/// be deleted.
#[test]
fn delete_confirm_flow() {
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    assert!(s.update(SettingsMsg::DeleteClicked).is_empty());
    let p = s.view().prompt.unwrap();
    assert_eq!(
        p.text,
        "Delete \"Work\"? Its saved password and TOTP secret are removed too."
    );
    assert_eq!(
        p.buttons,
        [
            (PromptChoice::Confirm, "Delete"),
            (PromptChoice::Cancel, "Cancel")
        ]
    );
    assert_eq!(p.default, PromptChoice::Confirm);
    assert!(
        s.update(SettingsMsg::Answer(PromptChoice::Cancel))
            .is_empty()
    );
    assert!(s.view().prompt.is_none());
    s.update(SettingsMsg::DeleteClicked);
    assert!(matches!(
        one_job(s.update(SettingsMsg::Answer(PromptChoice::Confirm))),
        Job::Delete(p) if p == id(P1)
    ));
    s.update(result(
        vec![profile(P2, "Home", "bob")],
        Outcome::Deleted {
            id: id(P1),
            keychain: Ok(()),
        },
    ));
    assert_eq!(s.view().selected, None);
    assert_eq!(s.view().rows.len(), 1);

    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    s.update(SettingsMsg::Active(Some(id(P1))));
    let v = s.view();
    assert!(!v.delete);
    assert_eq!(v.delete_tooltip, Some("Disconnect first"));
    assert!(s.update(SettingsMsg::DeleteClicked).is_empty());
    assert!(s.view().prompt.is_none());
    // The Profile becomes active while the confirmation is open: Confirm does nothing.
    s.update(SettingsMsg::Active(None));
    s.update(SettingsMsg::DeleteClicked);
    s.update(SettingsMsg::Active(Some(id(P1))));
    assert!(
        s.update(SettingsMsg::Answer(PromptChoice::Confirm))
            .is_empty()
    );
}

fn u(s: &str) -> Username {
    Username::try_from(s).unwrap()
}

fn pw(s: &str) -> crate::credentials::Password {
    crate::credentials::Password::parse(secrecy::SecretString::from(s.to_owned())).unwrap()
}

/// T08 (Guard 2, plan fix F1): the closed `keychain_plan` table, every row.
#[test]
fn keychain_plan_table() {
    use PasswordStatus::{NotStored, Stored, Unknown};
    let old = u("alice");
    let plan = |new: &str, remember: bool, typed: bool, status: PasswordStatus| {
        keychain_plan(
            PlanInput {
                old: Some(&old),
                new,
                remember,
                baseline_remember: status == Stored,
                status,
            },
            typed.then(|| pw("p")),
        )
        .kind()
    };
    let mv = |typed| PlanKind::Move {
        old: u("alice"),
        typed,
    };
    let drop_old = PlanKind::DropOld { old: u("alice") };
    // username same
    for st in [Stored, NotStored, Unknown] {
        assert_eq!(plan("alice", true, true, st), PlanKind::Set, "{st:?}");
        assert_eq!(plan("alice", true, false, st), PlanKind::Keep, "{st:?}");
    }
    assert_eq!(plan("alice", false, false, Stored), PlanKind::Remove);
    assert_eq!(plan("alice", false, false, NotStored), PlanKind::Keep);
    assert_eq!(plan("alice", false, false, Unknown), PlanKind::Keep);
    // username changed
    for st in [Stored, NotStored, Unknown] {
        assert_eq!(plan("bob", true, true, st), mv(true), "{st:?}");
    }
    assert_eq!(plan("bob", true, false, Stored), mv(false));
    assert_eq!(plan("bob", true, false, Unknown), mv(false));
    assert_eq!(plan("bob", true, false, NotStored), drop_old);
    assert_eq!(plan("bob", false, false, Stored), drop_old);
    assert_eq!(plan("bob", false, false, NotStored), drop_old);
    assert_eq!(plan("bob", false, false, Unknown), mv(false));
    // Remember off: a typed password never reaches a plan.
    for new in ["alice", "bob"] {
        for st in [Stored, NotStored, Unknown] {
            let k = plan(new, false, true, st);
            assert!(
                !matches!(k, PlanKind::Set | PlanKind::Move { typed: true, .. }),
                "{new} {st:?} {k:?}"
            );
        }
    }
    // Unknown never deletes without a move.
    for new in ["alice", "bob"] {
        for remember in [true, false] {
            for typed in [true, false] {
                let k = plan(new, remember, typed, Unknown);
                assert!(
                    !matches!(k, PlanKind::Remove | PlanKind::DropOld { .. }),
                    "{new} {remember} {typed} {k:?}"
                );
            }
        }
    }
    // Unknown, Remember ticked then unticked: not "turned off" → Keep.
    assert_eq!(
        keychain_plan(
            PlanInput {
                old: Some(&old),
                new: "alice",
                remember: false,
                baseline_remember: false,
                status: Unknown,
            },
            None
        )
        .kind(),
        PlanKind::Keep
    );
    // New Profiles.
    let new_plan = |remember, typed: bool| {
        keychain_plan(
            PlanInput {
                old: None,
                new: "carol",
                remember,
                baseline_remember: false,
                status: NotStored,
            },
            typed.then(|| pw("p")),
        )
        .kind()
    };
    assert_eq!(new_plan(true, true), PlanKind::Set);
    assert_eq!(new_plan(true, false), PlanKind::Keep);
    assert_eq!(new_plan(false, true), PlanKind::Keep);
    // The password in a plan is the one typed.
    match keychain_plan(
        PlanInput {
            old: None,
            new: "carol",
            remember: true,
            baseline_remember: false,
            status: NotStored,
        },
        Some(pw(PW)),
    ) {
        KeychainPlan::Set(p) => assert_eq!(p.expose_secret(), PW),
        other => panic!("{other:?}"),
    }
}

/// T08b (plan fix F1): the form each status starts with.
#[test]
fn initial_form_per_status() {
    // Task 042: a stored password is the `In Keychain` row (no placeholder of any length).
    let field = SecretRow::Field { cancel: false };
    for (status, remember, row, forget) in [
        (PasswordStatus::Stored, true, SecretRow::InKeychain, true),
        (PasswordStatus::NotStored, false, field, false),
        (PasswordStatus::Unknown, false, field, true),
    ] {
        let s = opened(&work(), P1, status);
        let v = s.view();
        assert_eq!(s.form().remember, remember, "{status:?}");
        assert_eq!(v.password_row, row, "{status:?}");
        assert_eq!(v.forget, forget, "{status:?}");
        assert!(!s.is_dirty(), "{status:?}");
    }
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    s.update(SettingsMsg::Add);
    let v = s.view();
    assert!(!s.form().remember);
    assert_eq!(v.password_row, field);
    assert!(!v.forget);
}

/// T09: 004's password rule refuses CR, LF, NUL and more than 1024 bytes in the field.
#[test]
fn password_rule_errors() {
    for (typed, rule) in [
        ("a\rb".to_owned(), PasswordRule::LineBreak),
        ("a\nb".to_owned(), PasswordRule::LineBreak),
        ("a\0b".to_owned(), PasswordRule::Nul),
        ("a".repeat(1025), PasswordRule::TooLong),
    ] {
        let mut s = opened(&work(), P1, PasswordStatus::NotStored);
        s.update(SettingsMsg::SetRemember(true));
        type_password(&mut s, &typed);
        assert!(s.update(SettingsMsg::Save).is_empty(), "{rule:?}");
        assert_eq!(
            s.view().errors,
            [(FormField::Password, text::password_text(rule))]
        );
    }
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    s.update(SettingsMsg::SetRemember(true));
    type_password(&mut s, &"a".repeat(1024));
    assert_eq!(save_job(&mut s).2.kind(), PlanKind::Set);
}

/// T10 (plan fix F4): Forget asks, then runs `Forget(id)` at once; a dirty username doesn't
/// change which items go; a new draft can't forget.
#[test]
fn forget_flow() {
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    set_field(&mut s, FormField::Username, "bob");
    assert!(s.update(SettingsMsg::ForgetClicked).is_empty());
    let p = s.view().prompt.unwrap();
    assert_eq!(
        p.text,
        "Forget the saved password for \"Work\"? Its saved session and TOTP secret are removed too."
    );
    assert!(matches!(
        one_job(s.update(SettingsMsg::Answer(PromptChoice::Confirm))),
        Job::Forget(p) if p == id(P1)
    ));
    s.update(result(
        work(),
        Outcome::Forgot {
            totp: crate::settings_model::TotpStatus::NotStored,
            id: id(P1),
            result: Ok(()),
            status: PasswordStatus::NotStored,
        },
    ));
    assert_eq!(s.form().fields.username, "bob", "dirty edits kept");
    assert!(!s.view().forget);
    assert!(!s.form().remember);
    // The next Status (switching back) carries the saved username, not the buffer.
    s.update(SettingsMsg::Revert);
    s.update(SettingsMsg::Select(id(P2)));
    s.update(result(
        work(),
        Outcome::Status {
            totp: crate::settings_model::TotpStatus::NotStored,
            id: id(P2),
            status: PasswordStatus::NotStored,
        },
    ));
    match one_job(s.update(SettingsMsg::Select(id(P1)))) {
        Job::Status { id: p, username } => {
            assert_eq!(p, id(P1));
            assert_eq!(username.as_str(), "alice");
        }
        other => panic!("{other:?}"),
    }
    // Locked → banner.
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    s.update(SettingsMsg::ForgetClicked);
    s.update(SettingsMsg::Answer(PromptChoice::Confirm));
    s.update(result(
        work(),
        Outcome::Forgot {
            totp: crate::settings_model::TotpStatus::NotStored,
            id: id(P1),
            result: Err(CredentialError::Locked),
            status: PasswordStatus::Unknown,
        },
    ));
    assert_eq!(
        s.view().banner.as_deref(),
        Some("Password not forgotten: the Keychain is locked")
    );
    // A new draft: Forget disabled and ignored.
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    s.update(SettingsMsg::Add);
    assert!(!s.view().forget);
    assert!(s.update(SettingsMsg::ForgetClicked).is_empty());
    assert!(s.view().prompt.is_none());
}

/// T11 + T24: the unsaved-changes prompt and each choice, for close, switch and add.
#[test]
fn unsaved_prompt_matrix() {
    // Clean close closes.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    assert!(is_close(&s.update(SettingsMsg::CloseRequested)));
    // Dirty close: prompt; Cancel keeps everything.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Name, "Work 2");
    assert!(s.update(SettingsMsg::CloseRequested).is_empty());
    let p = s.view().prompt.unwrap();
    assert_eq!(p.text, "Save changes to \"Work 2\"?");
    assert_eq!(
        p.buttons,
        [
            (PromptChoice::Save, "Save"),
            (PromptChoice::Discard, "Discard"),
            (PromptChoice::Cancel, "Cancel")
        ]
    );
    assert_eq!(p.default, PromptChoice::Save);
    assert!(
        s.update(SettingsMsg::Answer(PromptChoice::Cancel))
            .is_empty()
    );
    assert_eq!(s.form().fields.name, "Work 2");
    // Discard closes.
    s.update(SettingsMsg::CloseRequested);
    assert!(is_close(
        &s.update(SettingsMsg::Answer(PromptChoice::Discard))
    ));
    // Save (valid): a job, then the result closes.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Name, "Work 2");
    s.update(SettingsMsg::CloseRequested);
    assert!(matches!(
        one_job(s.update(SettingsMsg::Answer(PromptChoice::Save))),
        Job::Save { .. }
    ));
    let saved = vec![profile(P1, "Work 2", "alice"), profile(P2, "Home", "bob")];
    let fx = s.update(result(
        saved,
        Outcome::Saved {
            totp: crate::settings_model::TotpSave {
                status: crate::settings_model::TotpStatus::NotStored,
                failed: None,
            },
            id: id(P1),
            status: PasswordStatus::NotStored,
            keychain: KeychainOutcome::Done,
        },
    ));
    assert!(is_close(&fx));
    // Save (invalid): errors, no close, prompt gone.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Name, "");
    s.update(SettingsMsg::CloseRequested);
    assert!(s.update(SettingsMsg::Answer(PromptChoice::Save)).is_empty());
    assert_eq!(s.view().errors, [(FormField::Name, "Required")]);
    assert!(s.view().prompt.is_none());
    // Switch: Discard switches to the other Profile's fields.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Name, "Work 2");
    assert!(s.update(SettingsMsg::Select(id(P2))).is_empty());
    assert!(s.view().prompt.is_some());
    let j = one_job(s.update(SettingsMsg::Answer(PromptChoice::Discard)));
    assert!(matches!(j, Job::Status { id: p, .. } if p == id(P2)));
    assert_eq!(s.form().fields.name, "Home");
    // T24: a dirty new draft + Add → prompt; Discard starts a fresh draft.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    s.update(SettingsMsg::Add);
    fill_new(&mut s);
    assert!(s.update(SettingsMsg::Add).is_empty());
    assert!(s.view().prompt.is_some());
    assert!(
        s.update(SettingsMsg::Answer(PromptChoice::Discard))
            .is_empty()
    );
    assert_eq!(s.form().fields.server, "");
    assert_eq!(s.view().selected, Some(Selected::New));
}

/// Every message variant, with each prompt choice separately.
fn every_msg() -> Vec<SettingsMsg> {
    vec![
        SettingsMsg::Select(id(P2)),
        SettingsMsg::Add,
        SettingsMsg::Duplicate,
        SettingsMsg::DeleteClicked,
        SettingsMsg::ForgetClicked,
        SettingsMsg::RemoveTotpClicked,
        SettingsMsg::ClearFingerprint,
        SettingsMsg::SetRemember(false),
        SettingsMsg::SetRemember(true),
        SettingsMsg::SetProtocol(Protocol::Gp),
        SettingsMsg::SetRoutingMode(crate::profile::RoutingMode::Only),
        SettingsMsg::AddNetwork(RouteList::Include),
        SettingsMsg::AddNetwork(RouteList::Extra),
        SettingsMsg::RemoveNetwork(RouteList::Extra, 0),
        SettingsMsg::Save,
        SettingsMsg::Revert,
        SettingsMsg::CloseRequested,
        SettingsMsg::Answer(PromptChoice::Save),
        SettingsMsg::Answer(PromptChoice::Discard),
        SettingsMsg::Answer(PromptChoice::Confirm),
        SettingsMsg::Answer(PromptChoice::Cancel),
        result(work(), Outcome::Loaded),
        SettingsMsg::Active(Some(id(P2))),
    ]
}

/// The state as text, for "unchanged" checks (Debug prints ids and flags only).
fn snapshot(s: &SettingsState) -> String {
    format!(
        "{s:?} {:?} {:?} {:?}",
        s.view(),
        s.view().banner,
        (
            &s.form.fields.name,
            &s.form.fields.fingerprint,
            s.form.fields.protocol,
            s.form.remember
        )
    )
}

/// T12 (G4, plan fix F2): read-only disables every control and passes only its allow-list.
#[test]
fn read_only_filter_is_closed_allow_list() {
    let cause = ReadOnlyCause::Load(LoadError::UnknownKey {
        line: 3,
        key: Some("zz_marker_key".into()),
    });
    let allowed = |m: &SettingsMsg| {
        matches!(
            m,
            SettingsMsg::Select(_)
                | SettingsMsg::CloseRequested
                | SettingsMsg::Answer(PromptChoice::Cancel | PromptChoice::Discard)
                | SettingsMsg::Worker(_)
                | SettingsMsg::Active(_)
        )
    };
    let read_only_state = || {
        let mut s = opened(&work(), P1, PasswordStatus::Stored);
        s.update(SettingsMsg::Worker(JobResult {
            list: Vec::new(),
            read_only: Some(cause.clone()),
            outcome: Outcome::Loaded,
        }));
        s
    };
    let mut s = read_only_state();
    let v = s.view();
    assert!(
        !(v.add
            || v.duplicate
            || v.delete
            || v.fields
            || v.remember
            || v.password
            || v.forget
            || v.clear_fingerprint
            || v.save
            || v.revert)
    );
    assert_no_edit(&mut s);
    assert_eq!(
        v.banner.as_deref(),
        Some("Profiles are read-only: profiles.toml line 3: unknown key `zz_marker_key`")
    );
    for msg in every_msg() {
        if allowed(&msg) {
            continue;
        }
        let mut s = read_only_state();
        let before = snapshot(&s);
        assert!(s.update(msg.clone()).is_empty(), "{msg:?}");
        assert_eq!(snapshot(&s), before, "{msg:?}");
    }
    // `Unavailable` names no file text.
    assert_eq!(
        text::read_only_banner(&ReadOnlyCause::Unavailable),
        "Profiles are read-only: the Profile folder could not be opened"
    );
}

/// T12b: the store becomes read-only while the window is open (a Save refused `ReadOnly`).
#[test]
fn read_only_arrives_while_open() {
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    set_field(&mut s, FormField::Name, "Work 2");
    let _ = save_job(&mut s);
    s.update(SettingsMsg::Worker(JobResult {
        list: Vec::new(),
        read_only: Some(ReadOnlyCause::Unavailable),
        outcome: Outcome::SaveRefused(StoreError::ReadOnly),
    }));
    let v = s.view();
    assert!(!v.save && !v.fields && !v.add);
    assert!(v.banner.unwrap().starts_with("Profiles are read-only"));
    assert!(s.update(SettingsMsg::Save).is_empty());
}

/// T13: Keychain `Locked` on Save: the Profile is saved, a banner says so, the checkbox shows
/// what is stored.
#[test]
fn keychain_locked_on_save() {
    for (error, banner) in [
        (
            CredentialError::Locked,
            "Password not saved: the Keychain is locked",
        ),
        (
            CredentialError::AccessDenied,
            "Password not saved: Keychain access denied",
        ),
        (
            CredentialError::Other(-7),
            "Password not saved: Keychain error",
        ),
    ] {
        let mut s = opened(&work(), P1, PasswordStatus::NotStored);
        s.update(SettingsMsg::Add);
        fill_new(&mut s);
        s.update(SettingsMsg::SetRemember(true));
        type_password(&mut s, PW);
        let (_, _, plan) = save_job(&mut s);
        assert_eq!(plan.kind(), PlanKind::Set);
        let mut list = work();
        list.push(profile(P3, "New Profile", "carol"));
        s.update(result(
            list,
            Outcome::Saved {
                totp: crate::settings_model::TotpSave {
                    status: crate::settings_model::TotpStatus::NotStored,
                    failed: None,
                },
                id: id(P3),
                status: PasswordStatus::NotStored,
                keychain: KeychainOutcome::Failed {
                    op: KeychainOp::Set,
                    error,
                },
            },
        ));
        let v = s.view();
        assert_eq!(v.banner.as_deref(), Some(banner));
        assert_eq!(v.selected, Some(Selected::Existing(id(P3))));
        assert!(!s.form().remember);
        assert!(s.form().password.is_empty());
    }
}

/// T14 (plan fix F1): the plans of a username change.
#[test]
fn username_change_plans() {
    let mv = |typed| PlanKind::Move {
        old: u("alice"),
        typed,
    };
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    set_field(&mut s, FormField::Username, "carol");
    assert_eq!(save_job(&mut s).2.kind(), mv(false));
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    set_field(&mut s, FormField::Username, "carol");
    type_password(&mut s, PW);
    assert_eq!(save_job(&mut s).2.kind(), mv(true));
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    set_field(&mut s, FormField::Username, "carol");
    s.update(SettingsMsg::SetRemember(false));
    assert_eq!(
        save_job(&mut s).2.kind(),
        PlanKind::DropOld { old: u("alice") }
    );
    // Unknown, Remember untouched (off): move, never drop.
    let mut s = opened(&work(), P1, PasswordStatus::Unknown);
    set_field(&mut s, FormField::Username, "carol");
    assert_eq!(save_job(&mut s).2.kind(), mv(false));
    // Unknown, Remember ticked on: move.
    let mut s = opened(&work(), P1, PasswordStatus::Unknown);
    set_field(&mut s, FormField::Username, "carol");
    s.update(SettingsMsg::SetRemember(true));
    assert_eq!(save_job(&mut s).2.kind(), mv(false));
}

/// T15: the typed password is in no `Debug` output.
#[test]
fn debug_redacts_typed_password() {
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Username, "plantedusername");
    s.update(SettingsMsg::SetRemember(true));
    type_password(&mut s, PW);
    let texts = [
        format!("{s:?}"),
        format!("{s:#?}"),
        format!("{:?}", s.view()),
        format!("{:#?}", s.view()),
    ];
    let job = one_job(s.update(SettingsMsg::Save));
    for t in texts
        .iter()
        .chain([&format!("{job:?}"), &format!("{job:#?}")])
    {
        assert!(!t.contains(PW), "{t}");
        assert!(!t.contains("plantedusername"), "{t}");
    }
}

/// T16: the controls' states.
#[test]
fn controls_states_table() {
    let many = |n: usize| -> Vec<Profile> {
        (0..n)
            .map(|i| {
                let pid = format!("aaaaaaaa-aaaa-4aaa-8aaa-{i:012}");
                profile(&pid, &format!("P{i}"), "u")
            })
            .collect()
    };
    let list = many(99);
    let s = opened(&list, &list[0].id().to_string(), PasswordStatus::NotStored);
    let v = s.view();
    assert!(v.add && v.duplicate);
    assert_eq!(v.add_tooltip, None);
    let list = many(100);
    let mut s = opened(&list, &list[0].id().to_string(), PasswordStatus::NotStored);
    let v = s.view();
    assert!(!v.add && !v.duplicate);
    assert_eq!(v.add_tooltip, Some("At most 100 Profiles"));
    assert_eq!(v.duplicate_tooltip, Some("At most 100 Profiles"));
    assert!(s.update(SettingsMsg::Add).is_empty());
    assert!(s.update(SettingsMsg::Duplicate).is_empty());
    // No selection.
    let (mut s, _) = SettingsState::new(Vec::new(), None);
    s.update(result(Vec::new(), Outcome::Loaded));
    let v = s.view();
    assert!(!v.duplicate && !v.delete && !v.fields && !v.forget);
    // Clean: Save and Revert off; Remember off: password off.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    let v = s.view();
    assert!(!v.save && !v.revert && !v.password && !v.forget);
    s.update(SettingsMsg::SetRemember(true));
    let v = s.view();
    assert!(v.save && v.revert && v.password);
}

/// T17: the active Profile's editor shows the note.
#[test]
fn active_note() {
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    assert_eq!(s.view().note, None);
    s.update(SettingsMsg::Active(Some(id(P1))));
    assert_eq!(s.view().note, Some("Changes apply on next connect"));
    assert!(s.view().rows.iter().any(|r| r.id == id(P1) && r.active));
    s.update(SettingsMsg::Active(Some(id(P2))));
    assert_eq!(s.view().note, None);
}

/// T18 (R14, plan fix F2): while busy only the allow-list passes; a close prompt opened while
/// busy has no Save.
#[test]
fn busy_filter_is_closed_allow_list() {
    let allowed = |m: &SettingsMsg| {
        matches!(
            m,
            SettingsMsg::Worker(_)
                | SettingsMsg::Active(_)
                | SettingsMsg::CloseRequested
                | SettingsMsg::Answer(PromptChoice::Cancel | PromptChoice::Discard)
        )
    };
    let busy_state = || {
        let mut s = opened(&work(), P1, PasswordStatus::Stored);
        set_field(&mut s, FormField::Name, "Work 2");
        let _ = save_job(&mut s);
        assert!(s.is_busy());
        s
    };
    for msg in every_msg() {
        if allowed(&msg) {
            continue;
        }
        let mut s = busy_state();
        let before = snapshot(&s);
        assert!(s.update(msg.clone()).is_empty(), "{msg:?}");
        assert_eq!(snapshot(&s), before, "{msg:?}");
    }
    let mut s = busy_state();
    assert!(s.update(SettingsMsg::CloseRequested).is_empty());
    assert_eq!(
        s.view().prompt.unwrap().buttons,
        [
            (PromptChoice::Discard, "Discard"),
            (PromptChoice::Cancel, "Cancel")
        ]
    );
    assert!(s.update(SettingsMsg::Answer(PromptChoice::Save)).is_empty());
    assert!(s.view().prompt.is_some());
    // Busy and read-only together: the intersection (only Select is dropped beyond busy's).
    let mut s = busy_state();
    s.read_only = Some(ReadOnlyCause::Unavailable);
    let before = snapshot(&s);
    assert!(s.update(SettingsMsg::Select(id(P2))).is_empty());
    assert_eq!(snapshot(&s), before);
}

/// T19: the Agent quits with a dirty window: no prompt, no job.
#[test]
fn agent_quit_discards() {
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Name, "Work 2");
    s.update(SettingsMsg::SetRemember(true));
    type_password(&mut s, PW);
    assert!(s.on_agent_quit().is_empty());
    assert!(s.view().prompt.is_none());
    assert!(s.form().password.is_empty());
}

/// T21: every reason has a text for every field; spot rows of the table.
#[test]
fn field_texts_closed() {
    let reasons = [
        Reason::Empty,
        Reason::TooLong,
        Reason::ControlChar,
        Reason::Whitespace,
        Reason::LeadingDash,
        Reason::NotUnique,
        Reason::NotInList,
        Reason::OutOfRange,
        Reason::BadFormat,
        Reason::Scheme,
        Reason::UserInfo,
        Reason::Query,
        Reason::Fragment,
        Reason::EmptyHost,
        Reason::BadHost,
        Reason::UnclosedBracket,
        Reason::BadPort,
        Reason::BadPath,
    ];
    let fields = [
        FormField::Name,
        FormField::Server,
        FormField::Protocol,
        FormField::Username,
        FormField::AuthGroup,
        FormField::ReconnectTimeout,
        FormField::Password,
    ];
    for r in reasons {
        for f in fields {
            assert!(!text::field_text(f, r).is_empty(), "{f:?} {r:?}");
        }
    }
    assert_eq!(
        text::field_text(FormField::Name, Reason::NotUnique),
        "Another Profile has this name"
    );
    assert_eq!(
        text::field_text(FormField::ReconnectTimeout, Reason::OutOfRange),
        "Must be 10–3600 seconds"
    );
    assert_eq!(
        text::field_text(FormField::Server, Reason::BadPort),
        "Port must be 1–65535"
    );
    assert_eq!(
        text::field_text(FormField::Name, Reason::TooLong),
        "At most 64 characters"
    );
    assert_eq!(
        text::password_text(PasswordRule::TooLong),
        "At most 1024 bytes"
    );
    assert_eq!(
        text::keychain_error_text(CredentialError::Other(-1)),
        "Keychain error"
    );
    assert_eq!(
        text::store_banner(&StoreError::Io(std::io::ErrorKind::PermissionDenied)).as_deref(),
        Some("Not saved: profiles.toml could not be written (permission denied)")
    );
    assert_eq!(
        text::store_banner(&StoreError::Invalid(FieldError::new(
            Field::Name,
            Reason::Empty
        ))),
        None
    );
}

/// T22 + T23: Revert restores the baseline; Clear saves no fingerprint.
#[test]
fn revert_and_clear_fingerprint() {
    let list = vec![profile_with(P1, "Work", "alice", Some(PIN))];
    let mut s = opened(&list, P1, PasswordStatus::Stored);
    assert!(s.view().clear_fingerprint);
    set_field(&mut s, FormField::Name, "x");
    s.update(SettingsMsg::SetRemember(false));
    s.update(SettingsMsg::Save);
    s.update(result(
        list.clone(),
        Outcome::SaveRefused(StoreError::Io(std::io::ErrorKind::Other)),
    ));
    set_field(&mut s, FormField::Name, "");
    let _ = s.update(SettingsMsg::Save);
    assert_eq!(s.view().errors, [(FormField::Name, "Required")]);
    s.update(SettingsMsg::Revert);
    assert_eq!(s.form().fields.name, "Work");
    assert!(s.form().remember);
    assert!(s.form().password.is_empty());
    assert_eq!(s.view().errors, []);
    assert!(!s.is_dirty());
    s.update(SettingsMsg::ClearFingerprint);
    assert!(s.is_dirty());
    let (_, input, _) = save_job(&mut s);
    assert_eq!(input.server_fingerprint, None);
    let mut s = opened(&list, P1, PasswordStatus::Stored);
    set_field(&mut s, FormField::Name, "Work 2");
    let (_, input, _) = save_job(&mut s);
    assert_eq!(input.server_fingerprint.as_deref(), Some(PIN));
}

/// T25: a half-way move's banner, and the other Keychain step banners.
#[test]
fn keychain_banners() {
    assert_eq!(
        keychain_banner(KeychainOp::RemoveOld, CredentialError::Other(-1)),
        "The old saved password could not be removed; it is retried on the next Save"
    );
    assert_eq!(
        keychain_banner(KeychainOp::Move, CredentialError::Locked),
        "Password not moved: the Keychain is locked"
    );
    assert_eq!(
        keychain_banner(KeychainOp::Remove, CredentialError::AccessDenied),
        "Password not removed: Keychain access denied"
    );
    assert_eq!(
        keychain_banner(KeychainOp::RemoveCookie, CredentialError::Other(3)),
        "Saved session not removed: Keychain error"
    );
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    set_field(&mut s, FormField::Username, "carol");
    let _ = save_job(&mut s);
    s.update(result(
        vec![profile(P1, "Work", "carol"), profile(P2, "Home", "bob")],
        Outcome::Saved {
            totp: crate::settings_model::TotpSave {
                status: crate::settings_model::TotpStatus::NotStored,
                failed: None,
            },
            id: id(P1),
            status: PasswordStatus::Stored,
            keychain: KeychainOutcome::Failed {
                op: KeychainOp::RemoveOld,
                error: CredentialError::Other(-1),
            },
        },
    ));
    assert_eq!(
        s.view().banner.as_deref(),
        Some("The old saved password could not be removed; it is retried on the next Save")
    );
    assert!(s.form().remember);
}

/// The edit states of the window (review r1 F2): a name, the state, and whether the text
/// fields and the password may be edited in place.
fn edit_states() -> Vec<(&'static str, SettingsState, bool, bool)> {
    let read_only = |list: Vec<Profile>| {
        let mut s = opened(&work(), P1, PasswordStatus::Stored);
        s.update(SettingsMsg::Worker(JobResult {
            list,
            read_only: Some(ReadOnlyCause::Unavailable),
            outcome: Outcome::Loaded,
        }));
        s
    };
    let remember_on = || {
        let mut s = opened(&work(), P1, PasswordStatus::NotStored);
        s.update(SettingsMsg::SetRemember(true));
        s
    };
    let mut busy_save = remember_on();
    set_field(&mut busy_save, FormField::Name, "Work 2");
    assert!(matches!(
        one_job(busy_save.update(SettingsMsg::Save)),
        Job::Save { .. }
    ));
    let mut busy_status = remember_on();
    busy_status.update(SettingsMsg::Select(id(P2)));
    let mut busy_duplicate = remember_on();
    busy_duplicate.update(SettingsMsg::Duplicate);
    let mut delete_prompt = remember_on();
    delete_prompt.update(SettingsMsg::DeleteClicked);
    let mut forget_prompt = opened(&work(), P1, PasswordStatus::Stored);
    forget_prompt.update(SettingsMsg::ForgetClicked);
    let mut unsaved_prompt = remember_on();
    set_field(&mut unsaved_prompt, FormField::Name, "Work 2");
    unsaved_prompt.update(SettingsMsg::CloseRequested);
    let mut no_selection = opened(&work(), P1, PasswordStatus::NotStored);
    no_selection.update(result(Vec::new(), Outcome::Loaded));
    let mut draft = opened(&work(), P1, PasswordStatus::NotStored);
    draft.update(SettingsMsg::Add);
    draft.update(SettingsMsg::SetRemember(true));
    vec![
        ("read-only, Profile listed", read_only(work()), false, false),
        ("read-only, empty", read_only(Vec::new()), false, false),
        ("busy: Save", busy_save, false, false),
        ("busy: Status", busy_status, false, false),
        ("busy: Duplicate", busy_duplicate, false, false),
        ("prompt: Delete", delete_prompt, false, false),
        ("prompt: Forget", forget_prompt, false, false),
        ("prompt: unsaved", unsaved_prompt, false, false),
        ("no selection", no_selection, false, false),
        (
            "Remember off",
            opened(&work(), P1, PasswordStatus::NotStored),
            true,
            false,
        ),
        ("Remember on", remember_on(), true, true),
        ("new draft, Remember on", draft, true, true),
    ]
}

/// T58 (G4, review r1 F2): [`SettingsState::edit`] hands a text field over as `Edit` only
/// when the view's `fields` flag is on, and the password only when its `password` flag is on;
/// in every other state each one is `Show`.
#[test]
fn edit_access_follows_state() {
    for (name, mut s, fields, password) in edit_states() {
        let v = s.view();
        assert_eq!((v.fields, v.password), (fields, password), "{name}");
        let e = s.edit();
        for t in [
            e.name,
            e.server,
            e.username,
            e.auth_group,
            e.reconnect_timeout,
        ] {
            assert_eq!(matches!(t, Text::Edit(_)), fields, "{name}");
        }
        assert_eq!(matches!(e.password, Secret::Edit(_)), password, "{name}");
        if !fields && !password {
            assert_no_edit(&mut s);
        }
    }
}

/// T11b (AC9, review r1 F3): every message that replaces the editor's form asks first while
/// the form is dirty; each dirty shape (a field, a typed password, the checkbox) counts.
#[test]
fn replacing_the_form_while_dirty_prompts() {
    type MakeDirty = fn(&mut SettingsState);
    let dirt: [(&str, MakeDirty); 3] = [
        ("field", |s| {
            set_field(s, FormField::Server, "evil.example.com");
        }),
        ("password", |s| {
            s.update(SettingsMsg::SetRemember(true));
            type_password(s, PW);
        }),
        ("checkbox", |s| {
            s.update(SettingsMsg::SetRemember(true));
        }),
    ];
    let triggers = [
        (SettingsMsg::Select(id(P2)), After::Select(id(P2))),
        (SettingsMsg::Add, After::Add),
        (SettingsMsg::Duplicate, After::Duplicate),
        (SettingsMsg::CloseRequested, After::Close),
    ];
    for (dirty, make_dirty) in dirt {
        for (msg, then) in &triggers {
            let mut s = opened(&work(), P1, PasswordStatus::NotStored);
            make_dirty(&mut s);
            assert!(s.is_dirty(), "{dirty}");
            let before = snapshot(&s);
            assert!(s.update(msg.clone()).is_empty(), "{dirty} {msg:?}");
            assert_eq!(
                s.prompt(),
                Some(Prompt::Unsaved {
                    then: *then,
                    can_save: true
                }),
                "{dirty} {msg:?}"
            );
            // Cancel keeps the edits and runs nothing.
            assert!(
                s.update(SettingsMsg::Answer(PromptChoice::Cancel))
                    .is_empty()
            );
            assert_eq!(snapshot(&s), before, "{dirty} {msg:?}");
            assert!(s.is_dirty());
        }
    }
}

/// T11c (review r1 F3): Duplicate while dirty: Discard reverts then duplicates; Save saves,
/// then duplicates the saved Profile; clean Duplicate runs at once; at the cap nothing opens.
#[test]
fn duplicate_while_dirty_prompt_answers() {
    // Discard: the edit is dropped, then the Duplicate job of the selected Profile.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Server, "evil.example.com");
    s.update(SettingsMsg::Duplicate);
    let j = one_job(s.update(SettingsMsg::Answer(PromptChoice::Discard)));
    assert!(matches!(j, Job::Duplicate(p) if p == id(P1)), "{j:?}");
    assert_eq!(s.form().fields.server, "https://vpn.example.com");
    assert!(s.is_busy());
    // Save: the Save job first; its result runs the Duplicate.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Name, "Work 2");
    s.update(SettingsMsg::Duplicate);
    assert!(matches!(
        one_job(s.update(SettingsMsg::Answer(PromptChoice::Save))),
        Job::Save { .. }
    ));
    let saved = vec![profile(P1, "Work 2", "alice"), profile(P2, "Home", "bob")];
    let j = one_job(s.update(result(
        saved,
        Outcome::Saved {
            totp: crate::settings_model::TotpSave {
                status: crate::settings_model::TotpStatus::NotStored,
                failed: None,
            },
            id: id(P1),
            status: PasswordStatus::NotStored,
            keychain: KeychainOutcome::Done,
        },
    )));
    assert!(matches!(j, Job::Duplicate(p) if p == id(P1)), "{j:?}");
    // Save refused: no Duplicate, the edit stays.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Name, "Work 2");
    s.update(SettingsMsg::Duplicate);
    s.update(SettingsMsg::Answer(PromptChoice::Save));
    let fx = s.update(result(work(), Outcome::SaveRefused(StoreError::ReadOnly)));
    assert!(fx.is_empty(), "{fx:?}");
    assert_eq!(s.form().fields.name, "Work 2");
    // Clean: the job at once, no prompt.
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    assert!(matches!(
        one_job(s.update(SettingsMsg::Duplicate)),
        Job::Duplicate(_)
    ));
    assert!(s.prompt().is_none());
    // At the cap, dirty: no prompt, no job.
    let full: Vec<Profile> = (0..MAX_PROFILES)
        .map(|i| {
            let fields = ProfileFields::parse(&ProfileInput {
                name: format!("P{i:03}"),
                server_url: "vpn.example.com".into(),
                username: "alice".into(),
                ..ProfileInput::default()
            })
            .unwrap();
            Profile::new(ProfileId::new_v4(), fields)
        })
        .collect();
    let first = full
        .iter()
        .min_by_key(|p| p.fields().name().key())
        .unwrap()
        .id()
        .to_string();
    let mut s = opened(&full, &first, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Server, "evil.example.com");
    assert!(s.update(SettingsMsg::Duplicate).is_empty());
    assert!(s.prompt().is_none());
}

fn save_plan(s: &mut SettingsState) -> FingerprintPlan {
    match one_job(s.update(SettingsMsg::Save)) {
        Job::Save { fingerprint, .. } => fingerprint,
        other => panic!("{other:?}"),
    }
}

fn pinned_outcome(i: &str, pin: &str) -> Outcome {
    Outcome::Pinned {
        id: id(i),
        pin: crate::profile::Fingerprint::try_from(pin).unwrap(),
    }
}

/// Task 013 T23: a `Pin` result never changes `busy`; `Pinned` refreshes the list and moves the
/// selected Profile's form and baseline fingerprint together (dirty unchanged); `PinRefused`
/// refreshes the list only.
#[test]
fn pin_results_keep_busy_and_update_the_form() {
    let pinned_list = vec![
        profile_with(P1, "Work", "alice", Some(PIN)),
        profile(P2, "Home", "bob"),
    ];
    // Busy (a Save in flight) stays busy through a Pin result.
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    set_field(&mut s, FormField::Name, "Work 2");
    let _ = save_job(&mut s);
    assert!(s.is_busy());
    s.update(result(pinned_list.clone(), pinned_outcome(P1, PIN)));
    assert!(s.is_busy());
    s.update(result(
        work(),
        Outcome::PinRefused {
            id: id(P1),
            why: PinRefusal::Changed,
        },
    ));
    assert!(s.is_busy());
    // Not busy, dirty form of the same Profile: the pin shows, dirty stays, Save keeps it.
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    set_field(&mut s, FormField::Name, "Work 2");
    assert!(s.is_dirty());
    s.update(result(pinned_list.clone(), pinned_outcome(P1, PIN)));
    assert!(!s.is_busy());
    assert!(s.is_dirty());
    assert_eq!(s.form().fields.fingerprint.as_deref(), Some(PIN));
    assert_eq!(save_plan(&mut s), FingerprintPlan::Keep);
    // A clean form of the same Profile stays clean.
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    s.update(result(pinned_list.clone(), pinned_outcome(P1, PIN)));
    assert!(!s.is_dirty());
    assert_eq!(s.form().fields.fingerprint.as_deref(), Some(PIN));
    // Another Profile selected: only the list changes.
    let mut s = opened(&work(), P2, PasswordStatus::Stored);
    s.update(result(pinned_list.clone(), pinned_outcome(P1, PIN)));
    assert_eq!(s.form().fields.fingerprint, None);
    assert!(!s.is_dirty());
    // PinRefused leaves the form.
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    s.update(result(
        work(),
        Outcome::PinRefused {
            id: id(P1),
            why: PinRefusal::Gone,
        },
    ));
    assert_eq!(s.form().fields.fingerprint, None);
}

/// Task 013 T62 (core half): `Clear` only when the user pressed `Clear` on this Profile since
/// its form was loaded; `Revert`, another selection and a `Pinned` reset it.
#[test]
fn save_fingerprint_plan() {
    const NEW: &str = "pin-sha256:cHJlc2VudGVkLWJ5LXRoZS1zZXJ2ZXItdDAxMy10c3Q=";
    let list = vec![
        profile_with(P1, "Work", "alice", Some(PIN)),
        profile(P2, "Home", "bob"),
    ];
    // No Clear → Keep (pinned and pinless Profiles).
    for who in [P1, P2] {
        let mut s = opened(&list, who, PasswordStatus::Stored);
        set_field(&mut s, FormField::Name, "Renamed");
        assert_eq!(save_plan(&mut s), FingerprintPlan::Keep, "{who}");
    }
    // Clear → Clear.
    let mut s = opened(&list, P1, PasswordStatus::Stored);
    s.update(SettingsMsg::ClearFingerprint);
    assert_eq!(save_plan(&mut s), FingerprintPlan::Clear);
    // Clear then Revert → Keep.
    let mut s = opened(&list, P1, PasswordStatus::Stored);
    s.update(SettingsMsg::ClearFingerprint);
    s.update(SettingsMsg::Revert);
    set_field(&mut s, FormField::Name, "Renamed");
    assert_eq!(save_plan(&mut s), FingerprintPlan::Keep);
    // Clear, then a new pin stored for that Profile → Keep (the form shows the new pin).
    let mut s = opened(&list, P1, PasswordStatus::Stored);
    s.update(SettingsMsg::ClearFingerprint);
    let relisted = vec![
        profile_with(P1, "Work", "alice", Some(NEW)),
        profile(P2, "Home", "bob"),
    ];
    s.update(result(relisted, pinned_outcome(P1, NEW)));
    assert_eq!(s.form().fields.fingerprint.as_deref(), Some(NEW));
    set_field(&mut s, FormField::Name, "Renamed");
    assert_eq!(save_plan(&mut s), FingerprintPlan::Keep);
    // A new Profile → Keep (the worker writes `None` for a new one).
    let mut s = opened(&list, P2, PasswordStatus::NotStored);
    let _ = s.update(SettingsMsg::Add);
    set_field(&mut s, FormField::Name, "New");
    set_field(&mut s, FormField::Server, "vpn2.example.com");
    set_field(&mut s, FormField::Username, "carol");
    assert_eq!(save_plan(&mut s), FingerprintPlan::Keep);
}

fn sso_profile(i: &str, name: &str, user: &str) -> Profile {
    let mut input = profile(i, name, user).fields().to_input();
    input.auth = Some("sso".into());
    Profile::new(id(i), ProfileFields::parse(&input).unwrap())
}

/// T38 (AC2, task 020): the Authentication choice by protocol: enabled with `AnyConnect`; for
/// every other protocol disabled with the note, `SetAuth(Sso)` ignored; leaving `AnyConnect`
/// while SSO is chosen sets it back to Password.
#[test]
fn auth_choice_by_protocol() {
    use crate::profile::{Auth, Protocol};
    let mut s = opened(&work(), P1, PasswordStatus::NotStored);
    let v = s.view();
    assert_eq!(v.auth.choice, Auth::Password);
    assert!(v.auth.sso_enabled);
    assert_eq!(v.auth.note, None);
    for p in Protocol::ALL
        .into_iter()
        .filter(|p| *p != Protocol::Anyconnect)
    {
        let mut s = opened(&work(), P1, PasswordStatus::NotStored);
        s.update(SettingsMsg::SetProtocol(p));
        let v = s.view();
        assert!(!v.auth.sso_enabled, "{p:?}");
        assert_eq!(
            v.auth.note,
            Some("Single sign-on is supported for AnyConnect only"),
            "{p:?}"
        );
        s.update(SettingsMsg::SetAuth(Auth::Sso));
        assert_eq!(s.view().auth.choice, Auth::Password, "{p:?}");
    }
    s.update(SettingsMsg::SetAuth(Auth::Sso));
    assert_eq!(s.view().auth.choice, Auth::Sso);
    s.update(SettingsMsg::SetProtocol(Protocol::Gp));
    assert_eq!(s.view().auth.choice, Auth::Password);
    assert_eq!(s.form().fields.protocol, Protocol::Gp);
}

/// T39 (AC8, task 020): an SSO form hides the password rows, never edits or validates a
/// password, and saves `auth = "sso"`.
#[test]
fn sso_hides_password_rows() {
    use crate::profile::Auth;
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    assert!(s.view().password_rows);
    assert!(s.view().forget);
    s.update(SettingsMsg::SetRemember(true));
    type_password(&mut s, PW);
    s.update(SettingsMsg::SetAuth(Auth::Sso));
    let v = s.view();
    assert!(!v.password_rows);
    assert!(!v.remember);
    assert!(!v.password);
    assert!(!v.forget);
    assert!(matches!(s.edit().password, Secret::Show(b) if b.is_empty()));
    assert_eq!(s.edit().auth, Auth::Sso);
    let valid = validate(s.form()).ok().unwrap();
    assert!(valid.password.is_none());
    assert_eq!(valid.input.auth.as_deref(), Some("sso"));
    s.update(SettingsMsg::ForgetClicked);
    assert!(s.view().prompt.is_none(), "Forget is refused for SSO");
}

/// T40 (§8, task 020): switching a saved Profile from Password to SSO forgets its password
/// (`Forget` of the saved username; the cookie stays); SSO to SSO keeps; a new SSO Profile
/// keeps.
#[test]
fn switch_to_sso_forgets_password() {
    use crate::profile::{Auth, Username};
    let mut s = opened(&work(), P1, PasswordStatus::Stored);
    s.update(SettingsMsg::SetAuth(Auth::Sso));
    let (_, input, plan) = save_job(&mut s);
    assert_eq!(input.auth.as_deref(), Some("sso"));
    assert_eq!(
        plan.kind(),
        PlanKind::Forget {
            old: Username::try_from("alice").unwrap()
        }
    );
    let list = vec![sso_profile(P1, "Work", "alice"), profile(P2, "Home", "bob")];
    let mut s = opened(&list, P1, PasswordStatus::NotStored);
    assert_eq!(s.view().auth.choice, Auth::Sso);
    s.edit();
    if let Text::Edit(b) = s.edit().name {
        b.push('2');
    }
    let (_, _, plan) = save_job(&mut s);
    assert_eq!(plan.kind(), PlanKind::Keep);
    assert_eq!(
        sso_keychain_plan(None, None).kind(),
        PlanKind::Keep,
        "a new Profile"
    );
}

/// Task 045 AC3: the search text filters the list by name or server, case-insensitive; an
/// empty text keeps every row; at most `SEARCH_MAX` characters are kept; selection, form and
/// prompt don't change.
#[test]
fn search_filters_rows() {
    let list = vec![
        profile(P1, "Work", "alice"),
        Profile::new(
            id(P2),
            ProfileFields::parse(&ProfileInput {
                name: "Home".into(),
                server_url: "vpn.home.example".into(),
                username: "bob".into(),
                ..ProfileInput::default()
            })
            .unwrap(),
        ),
    ];
    let mut s = opened(&list, P1, PasswordStatus::NotStored);
    set_field(&mut s, FormField::Username, "dirty-user");
    let before = (
        s.view().selected,
        s.form.fields.username.clone(),
        s.view().prompt.is_some(),
    );
    let names = |s: &SettingsState| {
        s.view()
            .rows
            .iter()
            .map(|r| r.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&s), ["Home", "Work"]);
    for (q, want) in [
        ("wo", vec!["Work"]),
        ("WORK", vec!["Work"]),
        ("vpn.home", vec!["Home"]),
        ("example", vec!["Home", "Work"]),
        ("zzz", vec![]),
        ("", vec!["Home", "Work"]),
    ] {
        assert!(s.update(SettingsMsg::Search(q.into())).is_empty(), "{q}");
        assert_eq!(names(&s), want, "{q}");
        assert_eq!(s.view().search, q);
        assert_eq!(s.view().total, 2, "{q}");
        assert_eq!(
            (
                s.view().selected,
                s.form.fields.username.clone(),
                s.view().prompt.is_some()
            ),
            before,
            "{q}"
        );
    }
    // The selected row hidden by the search stays selected.
    s.update(SettingsMsg::Search("home".into()));
    assert_eq!(s.view().selected, before.0);
    // 64 characters kept, the 65th dropped.
    let long = "a".repeat(SEARCH_MAX + 1);
    s.update(SettingsMsg::Search(long));
    assert_eq!(s.view().search.chars().count(), SEARCH_MAX);
    // The rows carry the saved server.
    s.update(SettingsMsg::Search(String::new()));
    let servers: Vec<String> = s.view().rows.iter().map(|r| r.server.clone()).collect();
    assert_eq!(
        servers,
        ["https://vpn.home.example", "https://vpn.example.com"]
    );
}

/// Task 045: `Search` passes while busy and read-only, and is ignored while a prompt, the
/// import sheet or the History confirm is open (closed filter tables).
#[test]
fn search_filter_rows() {
    let search = SettingsMsg::Search("x".into());
    assert!(busy_passes(&search));
    assert!(read_only_passes(&search));
    assert!(!prompt_passes(&search));
    assert!(!sheet_passes(&search));
    assert!(!confirm_passes(&search));
    assert!(ends_recording(&search));
}

/// Task 045 §13 line 3: the selected Profile's reconnect timeout reaches the view (the
/// Reconnect policy card) and nothing of a typed password does.
#[test]
fn reconnect_timeout_in_view_and_no_secret() {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "alice".into(),
        reconnect_timeout_secs: Some(300),
        ..ProfileInput::default()
    })
    .unwrap();
    let mut s = opened(&[Profile::new(id(P1), fields)], P1, PasswordStatus::Stored);
    assert_eq!(s.view().reconnect_timeout, Some(300));
    assert_eq!(s.view().password_row, SecretRow::InKeychain);
    s.update(SettingsMsg::ChangeSecret(SecretKind::Password));
    type_password(&mut s, PW);
    for t in [format!("{s:?}"), format!("{:?}", s.view())] {
        assert!(!t.contains(PW), "{t}");
    }
    let s = opened(&work(), P1, PasswordStatus::Stored);
    assert_eq!(s.view().reconnect_timeout, None);
}
