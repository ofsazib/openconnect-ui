//! Task 019 T16–T22: the Settings window's TOTP secret field, `Remove TOTP` and their results.

use super::*;
use crate::credentials::CredentialError;
use crate::profile::{ProfileFields, Protocol};
use crate::totp::{Algorithm, Digits, TotpInputError};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const KEY: &str = "PLANTEDKEYQQQQQQ";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn profile(i: &str, name: &str) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        username: "alice".into(),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

fn work() -> Vec<Profile> {
    vec![profile(P1, "Work"), profile(P2, "Home")]
}

fn result(outcome: Outcome) -> SettingsMsg {
    SettingsMsg::Worker(JobResult {
        list: work(),
        read_only: None,
        outcome,
    })
}

fn jobs(effects: Vec<SettingsEffect>) -> Vec<Job> {
    effects
        .into_iter()
        .filter_map(|e| match e {
            SettingsEffect::Run(j) => Some(*j),
            _ => None,
        })
        .collect()
}

/// A state with P1 selected and its statuses answered.
fn opened(totp: TotpStatus) -> SettingsState {
    let (mut s, _) = SettingsState::new(work(), None);
    s.update(result(Outcome::Loaded));
    // `Loaded` selects the first row by name: "Home" (P2); switch to P1.
    s.update(result(Outcome::Status {
        id: id(P2),
        status: PasswordStatus::NotStored,
        totp: TotpStatus::NotStored,
    }));
    s.update(SettingsMsg::Select(id(P1)));
    s.update(result(Outcome::Status {
        id: id(P1),
        status: PasswordStatus::NotStored,
        totp,
    }));
    assert!(!s.is_busy());
    s
}

fn type_totp(s: &mut SettingsState, text: &str) {
    let Secret::Edit(b) = s.edit().totp else {
        panic!("the TOTP field is not editable")
    };
    b.clear();
    b.insert_text(text, 0);
}

fn saved(totp: TotpSave) -> SettingsMsg {
    result(Outcome::Saved {
        id: id(P1),
        status: PasswordStatus::NotStored,
        keychain: KeychainOutcome::Done,
        totp,
    })
}

/// T16: the field, its hint and `Remove TOTP` by status and state.
#[test]
fn totp_view_flags() {
    // Task 042: a stored TOTP secret is the `In Keychain` row (no placeholder).
    let field = SecretRow::Field { cancel: false };
    for (status, row, remove) in [
        (TotpStatus::Stored, SecretRow::InKeychain, true),
        (TotpStatus::Unknown, field, true),
        (TotpStatus::NotStored, field, false),
    ] {
        let s = opened(status);
        let v = s.view();
        assert!(v.totp, "{status:?}");
        assert_eq!(v.totp_row, row, "{status:?}");
        assert_eq!(v.remove_totp, remove, "{status:?}");
        assert!(matches!(s.form().totp.as_str(), ""));
    }
    // A new draft: field editable, nothing to remove.
    let mut s = opened(TotpStatus::Stored);
    s.update(SettingsMsg::Add);
    let v = s.view();
    assert!(v.totp && !v.remove_totp && v.totp_row == field);
    // Busy (a job runs): field shown only, Remove off.
    let mut s = opened(TotpStatus::Stored);
    type_totp(&mut s, KEY);
    s.update(SettingsMsg::Save);
    assert!(s.is_busy());
    let v = s.view();
    assert!(!v.totp && !v.remove_totp);
    assert!(matches!(s.edit().totp, Secret::Show(_)));
    // Prompt open: off.
    let mut s = opened(TotpStatus::Stored);
    s.update(SettingsMsg::RemoveTotpClicked);
    assert!(!s.view().totp && !s.view().remove_totp);
    // Read-only store: off.
    let mut s = opened(TotpStatus::Stored);
    s.update(SettingsMsg::Worker(JobResult {
        list: Vec::new(),
        read_only: Some(ReadOnlyCause::Unavailable),
        outcome: Outcome::Loaded,
    }));
    assert!(!s.view().totp && !s.view().remove_totp);
    // Import sheet open: off.
    let mut s = opened(TotpStatus::Stored);
    s.update(SettingsMsg::OpenImport);
    assert!(!s.view().totp && !s.view().remove_totp);
}

/// T17: a valid TOTP makes the editor dirty and goes into the Save job; each refusal is an inline
/// error with its fixed text and no job.
#[test]
fn save_with_totp() {
    let mut s = opened(TotpStatus::NotStored);
    assert!(!s.view().save);
    type_totp(&mut s, &format!("otpauth://totp/x?secret={KEY}&digits=8"));
    assert!(s.is_dirty() && s.view().save);
    match jobs(s.update(SettingsMsg::Save)).as_slice() {
        [
            Job::Save {
                totp: Some(t),
                keychain,
                ..
            },
        ] => {
            assert_eq!(
                (t.algorithm(), t.digits()),
                (Algorithm::Sha1, Digits::Eight)
            );
            assert_eq!(keychain.kind(), PlanKind::Keep);
        }
        other => panic!("{other:?}"),
    }
    // No TOTP typed: the Save job carries none.
    let mut s = opened(TotpStatus::Stored);
    s.update(SettingsMsg::SetProtocol(Protocol::Gp));
    assert!(matches!(
        jobs(s.update(SettingsMsg::Save)).as_slice(),
        [Job::Save { totp: None, .. }]
    ));
    // Refusals: inline text, no job, and another field's error listed too.
    for (input, e) in [
        (
            "otpauth://hotp/x?secret=PLANTEDKEYQQQQQQ",
            TotpInputError::Hotp,
        ),
        ("PLANTEDKEY", TotpInputError::KeyTooShort),
        ("http://PLANTEDKEYQQQQQQ", TotpInputError::NotSupportedLink),
        ("PLANTEDKEYQQQQQ1", TotpInputError::BadBase32),
    ] {
        let mut s = opened(TotpStatus::NotStored);
        type_totp(&mut s, input);
        assert!(jobs(s.update(SettingsMsg::Save)).is_empty(), "{input}");
        let v = s.view();
        assert_eq!(
            v.error(FormField::Totp),
            Some(text::totp_text(e)),
            "{input}"
        );
        assert!(!v.error(FormField::Totp).unwrap().contains("PLANTED"));
        assert_eq!(
            s.form().totp.as_str(),
            input,
            "kept after a validation error"
        );
    }
    let mut s = opened(TotpStatus::NotStored);
    let Text::Edit(name) = s.edit().name else {
        panic!()
    };
    name.clear();
    type_totp(&mut s, "PLANTEDKEY");
    assert!(jobs(s.update(SettingsMsg::Save)).is_empty());
    let v = s.view();
    assert_eq!(v.error(FormField::Name), Some("Required"));
    assert_eq!(
        v.error(FormField::Totp),
        Some(text::totp_text(TotpInputError::KeyTooShort))
    );
}

/// One step applied to a state.
type Step = Box<dyn Fn(&mut SettingsState)>;

/// T18: the typed TOTP is cleared by every Save result, Revert, a Profile switch, Add and Quit.
#[test]
fn totp_buffer_cleared() {
    let ok = TotpSave {
        status: TotpStatus::Stored,
        failed: None,
    };
    let cases: Vec<(&str, Step)> = vec![
        (
            "saved",
            Box::new(move |s: &mut SettingsState| {
                s.update(SettingsMsg::Save);
                s.update(saved(ok));
            }),
        ),
        (
            "save refused",
            Box::new(|s: &mut SettingsState| {
                s.update(SettingsMsg::Save);
                s.update(result(Outcome::SaveRefused(StoreError::Io(
                    std::io::ErrorKind::Other,
                ))));
            }),
        ),
        (
            "revert",
            Box::new(|s: &mut SettingsState| {
                s.update(SettingsMsg::Revert);
            }),
        ),
        (
            "select",
            Box::new(|s: &mut SettingsState| {
                s.update(SettingsMsg::Select(id(P2)));
                s.update(SettingsMsg::Answer(PromptChoice::Discard));
            }),
        ),
        (
            "add",
            Box::new(|s: &mut SettingsState| {
                s.update(SettingsMsg::Add);
                s.update(SettingsMsg::Answer(PromptChoice::Discard));
            }),
        ),
        (
            "quit",
            Box::new(|s: &mut SettingsState| {
                let _ = s.on_agent_quit();
            }),
        ),
    ];
    for (name, step) in cases {
        let mut s = opened(TotpStatus::NotStored);
        type_totp(&mut s, KEY);
        step(&mut s);
        assert!(s.form().totp.is_empty(), "{name}");
    }
    // A Saved result sets the status (and the hint) from the outcome.
    let mut s = opened(TotpStatus::NotStored);
    type_totp(&mut s, KEY);
    s.update(SettingsMsg::Save);
    s.update(saved(ok));
    assert_eq!(s.view().totp_row, SecretRow::InKeychain);
    assert!(s.view().remove_totp);
}

/// T19: `Remove TOTP` asks, then runs `RemoveTotp(id)`; its result sets the status or a banner.
#[test]
fn remove_totp_prompt() {
    let mut s = opened(TotpStatus::Stored);
    assert!(s.update(SettingsMsg::RemoveTotpClicked).is_empty());
    let p = s.view().prompt.unwrap();
    assert_eq!(p.text, "Remove the saved TOTP secret for \"Work\"?");
    assert_eq!(
        p.buttons,
        vec![
            (PromptChoice::Confirm, "Remove"),
            (PromptChoice::Cancel, "Cancel")
        ]
    );
    assert_eq!(p.default, PromptChoice::Confirm);
    // Cancel: nothing.
    assert!(
        s.update(SettingsMsg::Answer(PromptChoice::Cancel))
            .is_empty()
    );
    assert!(s.view().prompt.is_none() && !s.is_busy());
    // Confirm: the job, busy.
    s.update(SettingsMsg::RemoveTotpClicked);
    assert!(matches!(
        jobs(s.update(SettingsMsg::Answer(PromptChoice::Confirm))).as_slice(),
        [Job::RemoveTotp(p)] if *p == id(P1)
    ));
    assert!(s.is_busy());
    s.update(result(Outcome::TotpRemoved {
        id: id(P1),
        result: Ok(()),
        totp: TotpStatus::NotStored,
    }));
    assert!(!s.view().remove_totp && s.view().totp_row == (SecretRow::Field { cancel: false }));
    assert!(s.view().banner.is_none());
    // A failure: banner, status from the outcome.
    let mut s = opened(TotpStatus::Stored);
    s.update(SettingsMsg::RemoveTotpClicked);
    s.update(SettingsMsg::Answer(PromptChoice::Confirm));
    s.update(result(Outcome::TotpRemoved {
        id: id(P1),
        result: Err(CredentialError::Locked),
        totp: TotpStatus::Unknown,
    }));
    assert_eq!(
        s.view().banner.as_deref(),
        Some("TOTP secret not removed: the Keychain is locked")
    );
    assert!(s.view().remove_totp);
    // NotStored: the click opens nothing.
    let mut s = opened(TotpStatus::NotStored);
    assert!(s.update(SettingsMsg::RemoveTotpClicked).is_empty());
    assert!(s.view().prompt.is_none());
}

/// T20 / T27 (model side): the Forget result's TOTP status; the Save banners.
#[test]
fn forget_and_save_banners() {
    let mut s = opened(TotpStatus::Stored);
    s.update(result(Outcome::Status {
        id: id(P1),
        status: PasswordStatus::Stored,
        totp: TotpStatus::Stored,
    }));
    s.update(SettingsMsg::ForgetClicked);
    s.update(SettingsMsg::Answer(PromptChoice::Confirm));
    s.update(result(Outcome::Forgot {
        id: id(P1),
        result: Ok(()),
        status: PasswordStatus::NotStored,
        totp: TotpStatus::NotStored,
    }));
    assert!(!s.view().remove_totp);
    let rows = [
        (
            KeychainOutcome::Done,
            Some(CredentialError::Locked),
            Some("TOTP secret not saved: the Keychain is locked"),
        ),
        (
            KeychainOutcome::Failed {
                op: KeychainOp::Set,
                error: CredentialError::AccessDenied,
            },
            Some(CredentialError::Locked),
            Some(
                "Password not saved: Keychain access denied; TOTP secret not saved: the Keychain is locked",
            ),
        ),
        (KeychainOutcome::Done, None, None),
    ];
    for (keychain, failed, banner) in rows {
        let mut s = opened(TotpStatus::NotStored);
        type_totp(&mut s, KEY);
        s.update(SettingsMsg::Save);
        s.update(result(Outcome::Saved {
            id: id(P1),
            status: PasswordStatus::NotStored,
            keychain,
            totp: TotpSave {
                status: TotpStatus::NotStored,
                failed,
            },
        }));
        assert_eq!(s.view().banner.as_deref(), banner);
    }
}

/// T12 (model side): the closed error-text tables place `InvalidTotp` in their generic bucket.
#[test]
fn invalid_totp_texts() {
    assert_eq!(
        text::keychain_error_text(CredentialError::InvalidTotp),
        "Keychain error"
    );
    assert_eq!(
        crate::ui_model::text::save_note_text(CredentialError::InvalidTotp),
        "Password not saved: Keychain error"
    );
}

/// T21: `RemoveTotpClicked` passes none of the busy, read-only, prompt and sheet filters.
#[test]
fn remove_totp_filtered() {
    // Busy.
    let mut s = opened(TotpStatus::Stored);
    s.update(SettingsMsg::SetProtocol(Protocol::Gp));
    s.update(SettingsMsg::Save);
    assert!(s.update(SettingsMsg::RemoveTotpClicked).is_empty());
    assert!(s.view().prompt.is_none());
    // Prompt open (Forget's).
    let mut s = opened(TotpStatus::Stored);
    s.update(result(Outcome::Status {
        id: id(P1),
        status: PasswordStatus::Stored,
        totp: TotpStatus::Stored,
    }));
    s.update(SettingsMsg::ForgetClicked);
    s.update(SettingsMsg::RemoveTotpClicked);
    assert_eq!(s.prompt(), Some(Prompt::ConfirmForget(id(P1))));
    // Sheet open.
    let mut s = opened(TotpStatus::Stored);
    s.update(SettingsMsg::OpenImport);
    s.update(SettingsMsg::RemoveTotpClicked);
    assert!(s.prompt().is_none());
    // Read-only.
    let mut s = opened(TotpStatus::Stored);
    s.update(SettingsMsg::Worker(JobResult {
        list: work(),
        read_only: Some(ReadOnlyCause::Unavailable),
        outcome: Outcome::Status {
            id: id(P1),
            status: PasswordStatus::NotStored,
            totp: TotpStatus::Stored,
        },
    }));
    s.update(SettingsMsg::RemoveTotpClicked);
    assert!(s.prompt().is_none());
}

/// T22: the typed and the saved TOTP never appear in the state's or the view's text.
#[test]
fn totp_never_in_state_text() {
    let mut s = opened(TotpStatus::NotStored);
    type_totp(&mut s, KEY);
    let check = |s: &SettingsState| {
        let v = s.view();
        let mut texts = vec![format!("{s:?}"), format!("{s:#?}"), format!("{v:?}")];
        texts.extend(v.banner.clone());
        texts.extend(v.errors.iter().map(|(_, t)| (*t).to_owned()));
        texts.extend(v.prompt.as_ref().map(|p| p.text.clone()));
        if v.totp_row == SecretRow::InKeychain {
            texts.push(text::IN_KEYCHAIN.to_owned());
        }
        for t in texts {
            assert!(!t.contains("PLANTED"), "{t}");
        }
    };
    check(&s);
    let job = jobs(s.update(SettingsMsg::Save));
    assert!(!format!("{job:?} {job:#?}").contains("PLANTED"));
    check(&s);
    s.update(saved(TotpSave {
        status: TotpStatus::Stored,
        failed: None,
    }));
    check(&s);
}

/// T54 (fix round 2, F5): the too-long text names bytes, the unit the 1024 cap counts (600
/// two-byte characters are 1200 bytes and are refused with it).
#[test]
fn too_long_text_says_bytes() {
    assert_eq!(
        text::totp_text(TotpInputError::TooLong),
        "At most 1024 bytes"
    );
    assert_eq!(
        crate::totp::parse_input(&"é".repeat(600)).map(drop),
        Err(TotpInputError::TooLong)
    );
}

/// T45 (task 020, AC8, D14): an SSO form hides 019's TOTP rows and refuses them: no field, no
/// `Remove TOTP`, the field only shown, a typed secret cleared, `RemoveTotpClicked` asks
/// nothing; back to Password they return.
#[test]
fn sso_hides_totp_rows() {
    use crate::profile::Auth;
    let mut s = opened(TotpStatus::Stored);
    let v = s.view();
    assert!(v.totp && v.remove_totp);
    type_totp(&mut s, KEY);
    s.update(SettingsMsg::SetAuth(Auth::Sso));
    let v = s.view();
    assert!(!v.password_rows);
    assert!(!v.totp, "the TOTP field is off for SSO");
    assert!(!v.remove_totp, "Remove TOTP is off for SSO");
    assert!(matches!(s.edit().totp, Secret::Show(b) if b.is_empty()));
    assert_eq!(s.form().totp.as_str(), "", "a typed TOTP secret is cleared");
    s.update(SettingsMsg::RemoveTotpClicked);
    assert!(s.view().prompt.is_none(), "Remove TOTP is refused for SSO");
    s.update(SettingsMsg::SetAuth(Auth::Password));
    let v = s.view();
    assert!(v.totp && v.remove_totp);
    assert!(matches!(s.edit().totp, Secret::Edit(_)));
}

/// T46 (task 020, AC8, D14): `validate` never yields a TOTP secret for an SSO form, even with a
/// valid key in the buffer; the same form with `Password` does.
#[test]
fn sso_form_never_yields_totp() {
    use crate::profile::Auth;
    let s = opened(TotpStatus::NotStored);
    let mut form = FormBuffers {
        fields: s.form().fields.clone(),
        ..FormBuffers::default()
    };
    form.totp.insert_text(KEY, 0);
    assert!(validate(&form).ok().unwrap().totp.is_some());
    form.fields.auth = Auth::Sso;
    let valid = validate(&form).ok().unwrap();
    assert!(valid.totp.is_none());
    assert_eq!(valid.input.auth.as_deref(), Some("sso"));
    form.totp.clear();
    form.totp.insert_text("not base32 !", 0);
    assert!(
        validate(&form).is_ok(),
        "an SSO form doesn't check the TOTP buffer"
    );
}

/// T49 (task 020): the banner of a failed TOTP delete on the switch to SSO.
#[test]
fn remove_totp_banner() {
    for e in [
        CredentialError::Locked,
        CredentialError::AccessDenied,
        CredentialError::Other(-1),
    ] {
        assert_eq!(
            keychain_banner(KeychainOp::RemoveTotp, e),
            format!("TOTP secret not removed: {}", text::keychain_error_text(e))
        );
    }
}
