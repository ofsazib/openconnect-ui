//! Task 033 T50–T59: the import sheet in the Settings view model.

use std::path::PathBuf;

use super::*;
use crate::import::cmdline::parse_command_line;
use crate::import::xml::parse_anyconnect;
use crate::profile::{Field, FieldError, ProfileFields, Reason};

fn profile(name: &str) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        username: "u".into(),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(ProfileId::new_v4(), fields)
}

fn many(n: usize) -> Vec<Profile> {
    (0..n).map(|i| profile(&format!("p{i}"))).collect()
}

fn result(list: &[Profile], outcome: Outcome) -> SettingsMsg {
    SettingsMsg::Worker(JobResult {
        list: list.to_vec(),
        read_only: None,
        outcome,
    })
}

/// A loaded state over `list`, not busy.
fn ready(list: &[Profile]) -> SettingsState {
    let (mut s, _) = SettingsState::new(list.to_vec(), None);
    let _ = s.update(result(list, Outcome::Loaded));
    if let Some(Selected::Existing(id)) = s.view().selected {
        let _ = s.update(result(
            list,
            Outcome::Status {
                totp: crate::settings_model::TotpStatus::NotStored,
                id,
                status: PasswordStatus::NotStored,
            },
        ));
    }
    assert!(!s.is_busy());
    s
}

fn imp(msg: ImportMsg) -> SettingsMsg {
    SettingsMsg::Import(msg)
}

/// Opens the sheet over `list`.
fn sheet(list: &[Profile]) -> SettingsState {
    let mut s = ready(list);
    assert!(s.update(SettingsMsg::OpenImport).is_empty());
    assert!(s.view().sheet.is_some());
    s
}

/// Pastes `text` and returns the read's seq.
fn paste_read(s: &mut SettingsState, text: &str) -> u64 {
    let Some(ImportEdit {
        paste: Secret::Edit(buf),
        ..
    }) = s.import_edit()
    else {
        panic!("paste not editable");
    };
    buf.insert_text(text, 0);
    match one_job(s.update(imp(ImportMsg::Read))) {
        Job::ReadImport {
            seq,
            source: ImportSource::Text(t),
        } => {
            assert_eq!(t.expose(), text);
            seq
        }
        other => panic!("{other:?}"),
    }
}

fn one_job(effects: Vec<SettingsEffect>) -> Job {
    let mut jobs: Vec<Job> = effects
        .into_iter()
        .map(|e| match e {
            SettingsEffect::Run(j) => *j,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(jobs.len(), 1);
    jobs.remove(0)
}

const XML3: &str = "<AnyConnectProfile><ServerList>\
    <HostEntry><HostName>A</HostName><HostAddress>a.example.com</HostAddress></HostEntry>\
    <HostEntry><HostName>B</HostName><HostAddress>b.example.com</HostAddress></HostEntry>\
    <HostEntry><HostName>Work</HostName><HostAddress>w.example.com</HostAddress></HostEntry>\
    </ServerList></AnyConnectProfile>";

/// The sheet over `list` showing `XML3`'s report.
fn previewed(list: &[Profile]) -> SettingsState {
    let mut s = sheet(list);
    let fx = s.update(imp(ImportMsg::FileChosen(Some(PathBuf::from("/x.xml")))));
    let Job::ReadImport { seq, source } = one_job(fx) else {
        panic!()
    };
    assert!(matches!(source, ImportSource::File(_)));
    let _ = s.update(result(
        list,
        Outcome::ImportRead {
            seq,
            result: parse_anyconnect(XML3.as_bytes()),
        },
    ));
    s
}

fn view(s: &SettingsState) -> ImportView {
    s.view().sheet.unwrap()
}

fn set_username(s: &mut SettingsState, text: &str) {
    let Some(ImportEdit {
        username: Text::Edit(u),
        ..
    }) = s.import_edit()
    else {
        panic!("username not editable");
    };
    text.clone_into(u);
}

/// T50: `Import…` states.
#[test]
fn import_button_states() {
    let s = ready(&many(2));
    assert!(s.view().import);
    assert_eq!(s.view().import_tooltip, None);
    let s = ready(&many(100));
    assert!(!s.view().import);
    assert_eq!(s.view().import_tooltip, Some("At most 100 Profiles"));
    let mut at_cap = ready(&many(100));
    assert!(at_cap.update(SettingsMsg::OpenImport).is_empty());
    assert!(at_cap.view().sheet.is_none());
    let (busy, _) = SettingsState::new(many(1), None);
    assert!(!busy.view().import);
    let mut ro = ready(&many(1));
    let _ = ro.update(SettingsMsg::Worker(JobResult {
        list: Vec::new(),
        read_only: Some(ReadOnlyCause::Unavailable),
        outcome: Outcome::Loaded,
    }));
    assert!(!ro.view().import);
    let _ = ro.update(SettingsMsg::OpenImport);
    assert!(ro.view().sheet.is_none());
    let list = many(1);
    let mut prompt = ready(&list);
    let _ = prompt.update(SettingsMsg::DeleteClicked);
    assert!(prompt.prompt().is_some());
    assert!(!prompt.view().import);
    let open = sheet(&list);
    assert!(
        !open.view().import,
        "a second Import… while the sheet is open"
    );
    assert!(!open.view().add);
    assert!(!open.view().list);
}

/// T51: `Read` sends one job and clears the paste box.
#[test]
fn read_sends_job_and_clears_paste() {
    let list = many(1);
    let mut s = sheet(&list);
    assert!(s.update(imp(ImportMsg::Read)).is_empty(), "empty paste");
    let seq = paste_read(&mut s, "openconnect -u alice vpn2.example.com");
    assert_ne!(seq, 0, "0 is a new sheet's no-read value");
    assert_eq!(s.import_sheet().unwrap().status(), SheetStatus::Reading);
    assert!(view(&s).reading);
    assert_eq!(view(&s).status.as_deref(), Some("Reading…"));
    let Some(ImportEdit {
        paste: Secret::Edit(buf),
        ..
    }) = s.import_edit()
    else {
        panic!()
    };
    assert!(buf.is_empty());
    let _ = s.update(result(
        &list,
        Outcome::ImportRead {
            seq,
            result: parse_command_line("openconnect -u alice vpn2.example.com"),
        },
    ));
    let v = view(&s);
    assert_eq!(v.rows.len(), 1);
    assert!(v.rows[0].checked);
    assert_eq!(v.rows[0].name, "vpn2.example.com");
    assert_eq!(v.rows[0].server, "https://vpn2.example.com");
    assert_eq!(v.rows[0].username, "alice");
    assert!(v.import);
}

/// T52 (AC5): `Import` sends exactly the checked candidates.
#[test]
fn import_sends_exactly_the_checked() {
    let list = many(1);
    let mut s = previewed(&list);
    set_username(&mut s, "bob");
    let _ = s.update(imp(ImportMsg::Toggle(1, false)));
    let Job::Import { inputs } = one_job(s.update(imp(ImportMsg::Import))) else {
        panic!()
    };
    let names: Vec<_> = inputs.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["A", "Work"]);
    assert!(inputs.iter().all(|i| i.username == "bob"));
    // T43 (task 020): imported Profiles sign in with a password.
    for i in &inputs {
        assert_eq!(i.auth, None);
        assert_eq!(
            crate::profile::ProfileFields::parse(i).unwrap().auth(),
            crate::profile::Auth::Password
        );
    }
    assert!(s.is_busy());
    let mut s = previewed(&list);
    set_username(&mut s, "bob");
    for i in 0..3 {
        let _ = s.update(imp(ImportMsg::Toggle(i, false)));
    }
    assert!(!view(&s).import);
    assert!(s.update(imp(ImportMsg::Import)).is_empty());
}

/// T53 (AC5): `Cancel` sends nothing; late and stale reads are ignored.
#[test]
fn cancel_writes_nothing() {
    let list = many(1);
    let mut s = previewed(&list);
    assert!(s.update(imp(ImportMsg::Cancel)).is_empty());
    assert!(s.view().sheet.is_none());
    let mut s = sheet(&list);
    let seq = paste_read(&mut s, "openconnect vpn.example.com");
    let _ = s.update(imp(ImportMsg::Cancel));
    let _ = s.update(result(
        &list,
        Outcome::ImportRead {
            seq,
            result: parse_command_line("openconnect vpn.example.com"),
        },
    ));
    assert!(s.view().sheet.is_none());
    let mut s = sheet(&list);
    let old = paste_read(&mut s, "openconnect old.example.com");
    let new = paste_read(&mut s, "openconnect new.example.com");
    let _ = s.update(result(
        &list,
        Outcome::ImportRead {
            seq: old,
            result: parse_command_line("openconnect old.example.com"),
        },
    ));
    assert!(view(&s).reading, "stale result ignored");
    let _ = s.update(result(
        &list,
        Outcome::ImportRead {
            seq: new,
            result: parse_command_line("openconnect new.example.com"),
        },
    ));
    assert_eq!(view(&s).rows[0].name, "new.example.com");
}

/// The read number of a sheet effect.
fn read_seq(effects: Vec<SettingsEffect>) -> u64 {
    match one_job(effects) {
        Job::ReadImport { seq, .. } => seq,
        other => panic!("{other:?}"),
    }
}

const OLD_XML: &str = "<AnyConnectProfile><ServerList><HostEntry><HostName>Old</HostName>\
    <HostAddress>cancelled.example.com</HostAddress></HostEntry></ServerList></AnyConnectProfile>";

/// How a read is started (the three read controls).
#[derive(Clone, Copy, Debug)]
enum Start {
    File,
    Find,
    Paste,
}

fn start(s: &mut SettingsState, how: Start) -> u64 {
    match how {
        Start::File => read_seq(s.update(imp(ImportMsg::FileChosen(Some("/c.xml".into()))))),
        Start::Find => read_seq(s.update(imp(ImportMsg::Find))),
        Start::Paste => paste_read(s, "openconnect new.example.com"),
    }
}

/// T53b (round 2, r1 F2): a read of a cancelled sheet, or of a closed window, never fills a later
/// sheet: every read gets a number no earlier read in the process got. Parametrized over the
/// three read controls of the cancelled sheet and of the new one.
#[test]
fn cancelled_sheet_read_never_fills_the_next_sheet() {
    let list = many(1);
    let all = [Start::File, Start::Find, Start::Paste];
    for old_how in all {
        for new_how in all {
            let mut s = ready(&list);
            s.update(SettingsMsg::OpenImport);
            let old = start(&mut s, old_how);
            s.update(imp(ImportMsg::Cancel));
            s.update(SettingsMsg::OpenImport);
            let new = start(&mut s, new_how);
            assert_ne!(old, new, "{old_how:?} → {new_how:?}");
            s.update(result(
                &list,
                Outcome::ImportRead {
                    seq: old,
                    result: parse_anyconnect(OLD_XML.as_bytes()),
                },
            ));
            assert!(
                view(&s).reading,
                "{old_how:?} → {new_how:?}: cancelled sheet's read ignored"
            );
            assert!(view(&s).rows.is_empty());
            s.update(result(
                &list,
                Outcome::ImportRead {
                    seq: new,
                    result: parse_command_line("openconnect new.example.com"),
                },
            ));
            assert_eq!(view(&s).rows.len(), 1, "{old_how:?} → {new_how:?}");
            assert_eq!(view(&s).rows[0].name, "new.example.com");
        }
    }
    // A window closed with a read running: the new window's state never matches its number.
    let mut first = ready(&list);
    first.update(SettingsMsg::OpenImport);
    let old = start(&mut first, Start::File);
    drop(first);
    let mut s = ready(&list);
    s.update(SettingsMsg::OpenImport);
    let new = start(&mut s, Start::File);
    assert_ne!(old, new);
    s.update(result(
        &list,
        Outcome::ImportRead {
            seq: old,
            result: parse_anyconnect(OLD_XML.as_bytes()),
        },
    ));
    assert!(view(&s).reading, "closed window's read ignored");
}

/// T54 (§8): at 98 Profiles only two of three fit.
#[test]
fn cap_offers_only_what_fits() {
    let list = many(98);
    let mut s = previewed(&list);
    let v = view(&s);
    let checked: Vec<_> = v.rows.iter().map(|r| (r.checked, r.enabled)).collect();
    assert_eq!(checked, [(true, true), (true, true), (false, false)]);
    assert_eq!(
        v.note.as_deref(),
        Some("Only 2 more Profiles fit (at most 100)")
    );
    let _ = s.update(imp(ImportMsg::Toggle(2, true)));
    assert!(!view(&s).rows[2].checked);
    let _ = s.update(imp(ImportMsg::Toggle(0, false)));
    let _ = s.update(imp(ImportMsg::Toggle(2, true)));
    assert!(view(&s).rows[2].checked);
}

/// T55 (Q1): the shared username.
#[test]
fn shared_username_rules() {
    let list = many(1);
    let mut s = previewed(&list);
    for i in 1..3 {
        let _ = s.update(imp(ImportMsg::Toggle(i, false)));
    }
    let v = view(&s);
    assert!(!v.import);
    assert_eq!(
        v.username_needed.as_deref(),
        Some("Enter a username for 1 Profile")
    );
    set_username(&mut s, "-x");
    assert_eq!(view(&s).username_error, Some("Must not start with \"-\""));
    assert!(!view(&s).import);
    set_username(&mut s, "bob");
    assert!(view(&s).import);
    assert_eq!(view(&s).username_needed, None);
    let mut s = sheet(&list);
    let seq = paste_read(&mut s, "openconnect -u alice vpn.example.com");
    let _ = s.update(result(
        &list,
        Outcome::ImportRead {
            seq,
            result: parse_command_line("openconnect -u alice vpn.example.com"),
        },
    ));
    set_username(&mut s, "bob");
    let Job::Import { inputs } = one_job(s.update(imp(ImportMsg::Import))) else {
        panic!()
    };
    assert_eq!(inputs[0].username, "alice");
}

/// Every message variant, for the filter matrix.
fn all_messages(list: &[Profile]) -> Vec<SettingsMsg> {
    let id = list[0].id();
    vec![
        SettingsMsg::Select(id),
        SettingsMsg::Add,
        SettingsMsg::Duplicate,
        SettingsMsg::DeleteClicked,
        SettingsMsg::ForgetClicked,
        SettingsMsg::RemoveTotpClicked,
        SettingsMsg::ClearFingerprint,
        SettingsMsg::SetRemember(true),
        SettingsMsg::SetProtocol(crate::profile::Protocol::Gp),
        SettingsMsg::Save,
        SettingsMsg::Revert,
        SettingsMsg::CloseRequested,
        SettingsMsg::Answer(PromptChoice::Cancel),
        SettingsMsg::Answer(PromptChoice::Confirm),
        SettingsMsg::OpenImport,
        SettingsMsg::SetOpenAtLogin(true),
        SettingsMsg::OpenLoginItems,
    ]
}

/// Builds a state over a list (T56).
type Make = fn(&[Profile]) -> SettingsState;

/// T56 (G4, state matrix): with the sheet open (idle, reading, preview, importing) only the
/// sheet's own messages, `Worker` and `Active` act.
#[test]
fn sheet_message_filter_matrix() {
    let list = many(2);
    let states: Vec<(&str, Make)> = vec![
        ("idle", |l| sheet(l)),
        ("reading", |l| {
            let mut s = sheet(l);
            let _ = s.update(imp(ImportMsg::Find));
            s
        }),
        ("preview", |l| previewed(l)),
        ("importing", |l| {
            let mut s = previewed(l);
            set_username(&mut s, "bob");
            let _ = s.update(imp(ImportMsg::Import));
            assert!(s.is_busy());
            s
        }),
    ];
    for (name, make) in &states {
        for msg in all_messages(&list) {
            let mut s = make(&list);
            let before = s.view();
            let fx = s.update(msg.clone());
            assert!(fx.is_empty(), "{name} {msg:?}");
            assert_eq!(s.view(), before, "{name} {msg:?}");
        }
        let mut s = make(&list);
        let _ = s.update(SettingsMsg::Active(Some(list[0].id())));
        assert!(s.view().sheet.is_some());
    }
    // importing: no sheet message acts, Cancel included.
    let mut s = (states[3].1)(&list);
    let before = s.view();
    for msg in [
        ImportMsg::Cancel,
        ImportMsg::Find,
        ImportMsg::ChooseFile,
        ImportMsg::Read,
        ImportMsg::Toggle(0, false),
        ImportMsg::Import,
    ] {
        assert!(s.update(imp(msg)).is_empty());
        assert_eq!(s.view(), before);
    }
    // idle: each sheet message acts as stated.
    let mut s = sheet(&list);
    assert!(matches!(
        s.update(imp(ImportMsg::ChooseFile)).as_slice(),
        [SettingsEffect::ChooseFile]
    ));
    assert!(s.update(imp(ImportMsg::FileChosen(None))).is_empty());
    assert!(matches!(
        one_job(s.update(imp(ImportMsg::Find))),
        Job::ReadImport {
            source: ImportSource::Cisco,
            ..
        }
    ));
    // closed: sheet messages do nothing.
    let mut s = ready(&list);
    let before = s.view();
    for msg in [
        ImportMsg::Find,
        ImportMsg::Import,
        ImportMsg::Cancel,
        ImportMsg::Read,
    ] {
        assert!(s.update(imp(msg)).is_empty());
    }
    assert_eq!(s.view(), before);
}

/// T57 (AC5, §9b): the result of `Import`.
#[test]
fn import_result_handling() {
    let list = many(1);
    let mut s = previewed(&list);
    set_username(&mut s, "bob");
    let _ = s.update(imp(ImportMsg::Import));
    let selected = s.view().selected;
    let mut after = list.clone();
    after.extend([profile("A"), profile("B"), profile("Work")]);
    let ids = after[1..].iter().map(Profile::id).collect();
    let _ = s.update(result(&after, Outcome::Imported(ids)));
    let v = s.view();
    assert!(v.sheet.is_none());
    assert_eq!(v.rows.len(), 4);
    assert_eq!(v.banner.as_deref(), Some("Imported 3 Profiles"));
    assert_eq!(v.selected, selected);
    assert!(!s.is_busy());

    let mut s = previewed(&list);
    set_username(&mut s, "bob");
    let _ = s.update(imp(ImportMsg::Import));
    let _ = s.update(result(
        &list,
        Outcome::ImportRefused(StoreError::Io(std::io::ErrorKind::Other)),
    ));
    let v = s.view();
    let sheet = v.sheet.unwrap();
    assert_eq!(sheet.rows.len(), 3);
    assert_eq!(
        sheet.error.as_deref(),
        Some("Not imported: profiles.toml could not be written (other error)")
    );
    assert_eq!(v.rows.len(), 1);
    let _ = s.update(result(
        &list,
        Outcome::ImportRefused(StoreError::Invalid(FieldError::new(
            Field::Name,
            Reason::NotUnique,
        ))),
    ));
    assert_eq!(
        s.view().sheet.unwrap().error.as_deref(),
        Some("Not imported: field `name`: already used by another Profile")
    );
}

/// T58: the sheet's texts are closed tables.
#[test]
fn import_texts_closed_tables() {
    use crate::import::{FlagName, ImportError as E, Item, Shown, Why};
    let all = [
        E::TooLarge,
        E::NotUtf8,
        E::Dtd,
        E::Entity,
        E::ExternalReference,
        E::TooDeep,
        E::TooManyEntries,
        E::NotAnyConnectProfile,
        E::Malformed,
        E::ControlChar,
        E::MissingQuote,
        E::Empty,
        E::NoServer,
        E::MoreThanOneServer,
        E::NotOpenconnectCommand,
        E::ShellSyntax,
        E::NotRegularFile,
        E::Io(std::io::ErrorKind::NotFound),
        E::NoCiscoProfiles,
    ];
    let texts: std::collections::HashSet<_> =
        all.iter().map(|e| text::import_error_text(*e)).collect();
    assert_eq!(texts.len(), all.len());
    assert_eq!(
        text::import_error_text(E::NoCiscoProfiles),
        "No AnyConnect profiles found"
    );
    assert!(text::import_error_text(E::Dtd).starts_with("This file has a DTD"));
    assert_eq!(
        text::import_error_text(E::ShellSyntax),
        "Pipes, redirections, parentheses and command separators (; & or a line break) can't be \
         imported; paste the openconnect command alone"
    );
    assert_eq!(
        text::import_why_text(Why::Invalid(FieldError::new(
            Field::ServerUrl,
            Reason::Scheme
        ))),
        "server_url: scheme is not https"
    );
    assert_eq!(
        text::import_item_text(&Item::EntryElement {
            entry: Shown::new("Branch"),
            element: Shown::new("PrimaryProtocol")
        }),
        "Branch: PrimaryProtocol"
    );
    assert_eq!(
        text::import_item_text(&Item::Flag(FlagName::Known("--cafile"))),
        "--cafile"
    );
    assert_eq!(text::import_item_text(&Item::More(5)), "… and 5 more");
    // A refusal shown in the sheet.
    let list = many(1);
    let mut s = sheet(&list);
    let seq = paste_read(&mut s, "x");
    let _ = s.update(result(
        &list,
        Outcome::ImportRead {
            seq,
            result: Err(E::NoCiscoProfiles),
        },
    ));
    assert_eq!(
        view(&s).status.as_deref(),
        Some("No AnyConnect profiles found")
    );
    assert!(view(&s).rows.is_empty());
}

/// T59 (AC5): the preview shows the clash-renamed names.
#[test]
fn preview_shows_renamed_names() {
    let list = vec![profile("Work")];
    let mut s = previewed(&list);
    assert_eq!(view(&s).rows[2].name, "Work (imported)");
    let _ = s.update(imp(ImportMsg::Toggle(2, false)));
    assert_eq!(view(&s).rows[2].name, "Work (imported)");
}

/// T56b (merge with task 021): with the sheet open, a login-item result still reaches the
/// General section (it is a worker result, like `Worker`); `SetOpenAtLogin` and
/// `OpenLoginItems` are ignored until the sheet closes.
#[test]
fn sheet_passes_login_results_only() {
    use crate::login_item::{LoginItemJob, LoginItemResult, LoginItemStatus};
    let list = many(1);
    let (mut s, fx) = SettingsState::new(list.clone(), None);
    let read = fx
        .into_iter()
        .find_map(|e| match e {
            SettingsEffect::LoginItem(r) => Some(r),
            _ => None,
        })
        .unwrap();
    let _ = s.update(result(&list, Outcome::Loaded));
    if let Some(Selected::Existing(id)) = s.view().selected {
        let _ = s.update(result(
            &list,
            Outcome::Status {
                totp: crate::settings_model::TotpStatus::NotStored,
                id,
                status: PasswordStatus::NotStored,
            },
        ));
    }
    let _ = s.update(SettingsMsg::OpenImport);
    assert!(s.view().sheet.is_some());
    assert!(!s.view().general.enabled, "reading");
    let fx = s.update(SettingsMsg::LoginItemDone(LoginItemResult {
        epoch: read.epoch,
        job: LoginItemJob::Read,
        call: Ok(()),
        status: Ok(LoginItemStatus::Enabled),
        location: crate::login_item::AppLocation::Applications,
    }));
    assert!(fx.is_empty());
    let g = s.view().general;
    assert!(g.enabled && g.checked, "{g:?}");
    let before = s.view();
    for msg in [
        SettingsMsg::SetOpenAtLogin(false),
        SettingsMsg::OpenLoginItems,
    ] {
        assert!(s.update(msg.clone()).is_empty(), "{msg:?}");
        assert_eq!(s.view(), before, "{msg:?}");
    }
    let _ = s.update(SettingsMsg::Import(ImportMsg::Cancel));
    assert!(!s.update(SettingsMsg::SetOpenAtLogin(false)).is_empty());
}
