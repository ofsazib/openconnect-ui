//! Task 011 T28–T38: the Settings worker's rules ([`WorkerCore`]) against a real `ProfileStore`
//! in a temp dir and a recording credential store.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/recording.rs"]
mod recording;

use agent::runtime::settings_worker::{ProfileRepo, StaleItem, UnavailableRepo, WorkerCore};
use ocui_core::credentials::{CredentialError, CredentialStore, Password, SessionCookie};
use ocui_core::profile::{
    Field, FieldError, LoadError, Profile, ProfileId, ProfileInput, ProfileStore, Reason,
    StoreError, Username,
};
use ocui_core::redact::{ExposeSecret, SecretString};
use ocui_core::settings_model::{
    FingerprintPlan, Job, KeychainOp, KeychainOutcome, KeychainPlan, Outcome, PasswordStatus,
    ReadOnlyCause, SaveTarget, TotpSave, TotpStatus,
};
use recording::{Recording, TempRepo, call};

fn u(s: &str) -> Username {
    Username::try_from(s).unwrap()
}

fn pw(s: &str) -> Password {
    Password::parse(SecretString::from(s.to_owned())).unwrap()
}

fn input(name: &str, user: &str) -> ProfileInput {
    ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        protocol: Some("anyconnect".into()),
        username: user.into(),
        ..ProfileInput::default()
    }
}

fn save(id: Option<ProfileId>, name: &str, user: &str, keychain: KeychainPlan) -> Job {
    Job::Save {
        target: id.map_or(SaveTarget::New, SaveTarget::Existing),
        input: input(name, user),
        keychain,
        fingerprint: FingerprintPlan::Keep,
        totp: None,
    }
}

fn stored(creds: &Recording, id: ProfileId, user: &str) -> Option<String> {
    creds
        .inner
        .get(id, &u(user))
        .ok()
        .map(|p| p.expose_secret().to_owned())
}

/// T28: a new Profile with Remember on: add, `set` under the new id, then the status probe.
#[test]
fn set_then_status() {
    let mut repo = TempRepo::new();
    let creds = Recording::new();
    let mut core = WorkerCore::new();
    let r = core.run(
        save(
            None,
            "Work",
            "alice",
            KeychainPlan::Set(pw("PLANTED-pw-011")),
        ),
        &mut repo,
        creds.as_ref(),
    );
    let Outcome::Saved {
        id,
        status,
        keychain,
        ..
    } = r.outcome
    else {
        panic!("{:?}", r.outcome)
    };
    assert_eq!(repo.probe.take_log(), ["add"]);
    assert_eq!(
        creds.take_log(),
        [
            call("set", id, Some("alice")),
            call("has_password", id, Some("alice")),
            call("has_totp", id, None),
        ]
    );
    assert_eq!(
        (status, keychain),
        (PasswordStatus::Stored, KeychainOutcome::Done)
    );
    assert_eq!(
        stored(&creds, id, "alice").as_deref(),
        Some("PLANTED-pw-011")
    );
    assert_eq!(r.list.len(), 1);
}

/// T29 (outbound order): a store refusal makes no Keychain call.
#[test]
fn store_refusal_zero_keychain_calls() {
    for e in [
        StoreError::Invalid(FieldError::new(Field::Name, Reason::NotUnique)),
        StoreError::Io(std::io::ErrorKind::Other),
        StoreError::ReadOnly,
        StoreError::TooManyProfiles,
        StoreError::Encode,
    ] {
        let mut repo = TempRepo::new();
        let id = repo.seed("Work", "alice");
        let before = repo.store.list().to_vec();
        *repo.probe.refuse.lock().unwrap() = Some(e.clone());
        let creds = Recording::new();
        let r = WorkerCore::new().run(
            save(
                Some(id),
                "Work",
                "bob",
                KeychainPlan::Move {
                    old: u("alice"),
                    password: Some(pw("p")),
                },
            ),
            &mut repo,
            creds.as_ref(),
        );
        assert_eq!(r.outcome, Outcome::SaveRefused(e.clone()), "{e:?}");
        assert_eq!(creds.take_log(), Vec::<String>::new(), "{e:?}");
        assert_eq!(repo.store.list(), before.as_slice());
    }
    // The real store's own refusals: NotFound and a case-only duplicate name.
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let other = repo.seed("Home", "bob");
    let creds = Recording::new();
    let mut core = WorkerCore::new();
    let r = core.run(
        save(Some(other), "WORK", "bob", KeychainPlan::Set(pw("p"))),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(
        r.outcome,
        Outcome::SaveRefused(StoreError::Invalid(FieldError::new(
            Field::Name,
            Reason::NotUnique
        )))
    );
    let gone = ProfileId::new_v4();
    let r = core.run(
        save(Some(gone), "X", "x", KeychainPlan::Set(pw("p"))),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(r.outcome, Outcome::SaveRefused(StoreError::NotFound(gone)));
    assert_eq!(creds.take_log(), Vec::<String>::new());
    let _ = id;
}

/// T30 (Guard 2): plans without a typed password never call `set`; `Remove` deletes the
/// password only (the cookie stays).
#[test]
fn remember_off_never_sets() {
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let creds = Recording::new();
    creds.inner.set(id, &u("alice"), &pw("old")).unwrap();
    creds
        .inner
        .set_cookie(id, &SessionCookie::from_bytes(b"ck").unwrap())
        .unwrap();
    let mut core = WorkerCore::new();
    core.run(
        save(Some(id), "Work", "alice", KeychainPlan::Keep),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(
        creds.take_log(),
        [
            call("has_password", id, Some("alice")),
            call("has_totp", id, None)
        ]
    );
    let r = core.run(
        save(Some(id), "Work", "alice", KeychainPlan::Remove),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(
        creds.take_log(),
        [
            call("delete", id, Some("alice")),
            call("has_password", id, Some("alice")),
            call("has_totp", id, None),
        ]
    );
    assert!(matches!(
        r.outcome,
        Outcome::Saved {
            status: PasswordStatus::NotStored,
            ..
        }
    ));
    assert!(creds.inner.get_cookie(id).is_ok(), "the cookie stays");
    // Remove with nothing stored: NotFound counts as done.
    let r = core.run(
        save(Some(id), "Work", "alice", KeychainPlan::Remove),
        &mut repo,
        creds.as_ref(),
    );
    assert!(matches!(
        r.outcome,
        Outcome::Saved {
            keychain: KeychainOutcome::Done,
            ..
        }
    ));
    let r = core.run(
        save(
            Some(id),
            "Work",
            "carol",
            KeychainPlan::DropOld { old: u("alice") },
        ),
        &mut repo,
        creds.as_ref(),
    );
    assert!(matches!(
        r.outcome,
        Outcome::Saved {
            keychain: KeychainOutcome::Done,
            ..
        }
    ));
    assert!(!creds.take_log().iter().any(|c| c.starts_with("set(")));
}

/// T31: the move steps, and a failed `get` keeps the old item.
#[test]
#[allow(clippy::too_many_lines, reason = "one table of move cases")]
fn move_calls() {
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let creds = Recording::new();
    creds.inner.set(id, &u("alice"), &pw("old-pw")).unwrap();
    let mut core = WorkerCore::new();
    let r = core.run(
        save(
            Some(id),
            "Work",
            "bob",
            KeychainPlan::Move {
                old: u("alice"),
                password: None,
            },
        ),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(
        creds.take_log(),
        [
            call("get", id, Some("alice")),
            call("set", id, Some("bob")),
            call("delete", id, Some("alice")),
            call("delete_cookie", id, None),
            call("has_password", id, Some("bob")),
            call("has_totp", id, None),
        ]
    );
    assert!(matches!(
        r.outcome,
        Outcome::Saved {
            status: PasswordStatus::Stored,
            keychain: KeychainOutcome::Done,
            ..
        }
    ));
    assert_eq!(stored(&creds, id, "alice"), None);
    assert_eq!(stored(&creds, id, "bob").as_deref(), Some("old-pw"));
    // Typed password.
    core.run(
        save(
            Some(id),
            "Work",
            "carol",
            KeychainPlan::Move {
                old: u("bob"),
                password: Some(pw("new-pw")),
            },
        ),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(
        creds.take_log(),
        [
            call("set", id, Some("carol")),
            call("delete", id, Some("bob")),
            call("delete_cookie", id, None),
            call("has_password", id, Some("carol")),
            call("has_totp", id, None),
        ]
    );
    assert_eq!(stored(&creds, id, "carol").as_deref(), Some("new-pw"));
    // Nothing to move (get → NotFound): no set, delete old and the cookie.
    core.run(
        save(
            Some(id),
            "Work",
            "dave",
            KeychainPlan::Move {
                old: u("erin"),
                password: None,
            },
        ),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(
        creds.take_log(),
        [
            call("get", id, Some("erin")),
            call("delete", id, Some("erin")),
            call("delete_cookie", id, None),
            call("has_password", id, Some("dave")),
            call("has_totp", id, None),
        ]
    );
    // A failed get keeps the old item; the cookie still goes.
    creds.fail("get", CredentialError::Locked);
    let r = core.run(
        save(
            Some(id),
            "Work",
            "frank",
            KeychainPlan::Move {
                old: u("carol"),
                password: None,
            },
        ),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(
        creds.take_log(),
        [
            call("get", id, Some("carol")),
            call("delete_cookie", id, None),
            call("has_password", id, Some("frank")),
            call("has_totp", id, None),
        ]
    );
    assert!(matches!(
        r.outcome,
        Outcome::Saved {
            keychain: KeychainOutcome::Failed {
                op: KeychainOp::Move,
                error: CredentialError::Locked
            },
            ..
        }
    ));
    assert_eq!(stored(&creds, id, "carol").as_deref(), Some("new-pw"));
    // A failed set keeps the old item too.
    creds.heal();
    creds.fail("set", CredentialError::AccessDenied);
    core.run(
        save(
            Some(id),
            "Work",
            "gina",
            KeychainPlan::Move {
                old: u("carol"),
                password: None,
            },
        ),
        &mut repo,
        creds.as_ref(),
    );
    assert!(
        !creds
            .take_log()
            .contains(&call("delete", id, Some("carol")))
    );
    assert_eq!(stored(&creds, id, "carol").as_deref(), Some("new-pw"));
}

/// T32 (§8): delete(old) fails half-way → retried at the next Save; `Ok` or `NotFound` clears it.
#[test]
fn half_move_retried() {
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let other = repo.seed("Home", "zed");
    let creds = Recording::new();
    creds.inner.set(id, &u("alice"), &pw("pw")).unwrap();
    creds.fail("delete", CredentialError::Other(-1));
    let mut core = WorkerCore::new();
    let r = core.run(
        save(
            Some(id),
            "Work",
            "bob",
            KeychainPlan::Move {
                old: u("alice"),
                password: None,
            },
        ),
        &mut repo,
        creds.as_ref(),
    );
    assert!(matches!(
        r.outcome,
        Outcome::Saved {
            keychain: KeychainOutcome::Failed {
                op: KeychainOp::RemoveOld,
                ..
            },
            ..
        }
    ));
    assert_eq!(core.stale(), [StaleItem::Password(id, u("alice"))]);
    creds.heal();
    creds.take_log();
    core.run(
        save(Some(other), "Home", "zed", KeychainPlan::Keep),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(creds.take_log()[0], call("delete", id, Some("alice")));
    assert_eq!(core.stale(), []);
    assert_eq!(stored(&creds, id, "alice"), None);
    // A failed cookie delete is kept and retried; NotFound on the retry clears it.
    creds.fail("delete_cookie", CredentialError::Locked);
    core.run(
        save(
            Some(id),
            "Work",
            "carol",
            KeychainPlan::DropOld { old: u("bob") },
        ),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(core.stale(), [StaleItem::Cookie(id)]);
    creds.heal();
    core.run(Job::Forget(other), &mut repo, creds.as_ref());
    assert_eq!(core.stale(), []);
}

/// T33: `set` refused (`Locked`): the Profile is saved, the result says so, nothing is stored.
#[test]
fn locked_set() {
    let mut repo = TempRepo::new();
    let creds = Recording::new();
    creds.fail("set", CredentialError::Locked);
    let r = WorkerCore::new().run(
        save(None, "Work", "alice", KeychainPlan::Set(pw("p"))),
        &mut repo,
        creds.as_ref(),
    );
    let Outcome::Saved {
        id,
        status,
        keychain,
        ..
    } = r.outcome
    else {
        panic!()
    };
    assert_eq!(status, PasswordStatus::NotStored);
    assert_eq!(
        keychain,
        KeychainOutcome::Failed {
            op: KeychainOp::Set,
            error: CredentialError::Locked
        }
    );
    assert_eq!(repo.store.list().len(), 1);
    assert_eq!(repo.store.list()[0].id(), id);
}

/// T34 (Guard 3): Delete removes the store row and only this Profile's items, with two Profiles
/// sharing a username.
#[test]
fn delete_isolated_to_its_profile() {
    let mut repo = TempRepo::new();
    let p1 = repo.seed("Work", "shared");
    let p2 = repo.seed("Home", "shared");
    let creds = Recording::new();
    for p in [p1, p2] {
        creds.inner.set(p, &u("shared"), &pw("pw")).unwrap();
        creds
            .inner
            .set_cookie(p, &SessionCookie::from_bytes(b"ck").unwrap())
            .unwrap();
    }
    let r = WorkerCore::new().run(Job::Delete(p1), &mut repo, creds.as_ref());
    assert_eq!(repo.probe.take_log(), [format!("delete({p1})")]);
    assert_eq!(creds.take_log(), [call("delete_all", p1, None)]);
    assert_eq!(
        r.outcome,
        Outcome::Deleted {
            id: p1,
            keychain: Ok(())
        }
    );
    assert!(creds.inner.get(p2, &u("shared")).is_ok());
    assert!(creds.inner.get_cookie(p2).is_ok());
    assert_eq!(
        creds.inner.get(p1, &u("shared")).err(),
        Some(CredentialError::NotFound)
    );
    assert_eq!(
        creds.inner.get_cookie(p1).err(),
        Some(CredentialError::NotFound)
    );
    assert_eq!(r.list.len(), 1);
    // A refused delete makes no Keychain call; a failed Keychain delete is retried later.
    *repo.probe.refuse.lock().unwrap() = Some(StoreError::Io(std::io::ErrorKind::Other));
    let r = WorkerCore::new().run(Job::Delete(p2), &mut repo, creds.as_ref());
    assert!(matches!(r.outcome, Outcome::DeleteRefused(_)));
    assert_eq!(creds.take_log(), Vec::<String>::new());
    *repo.probe.refuse.lock().unwrap() = None;
    creds.fail("delete_all", CredentialError::Locked);
    let mut core = WorkerCore::new();
    let r = core.run(Job::Delete(p2), &mut repo, creds.as_ref());
    assert_eq!(
        r.outcome,
        Outcome::Deleted {
            id: p2,
            keychain: Err(CredentialError::Locked)
        }
    );
    assert_eq!(core.stale(), [StaleItem::AllOf(p2)]);
}

/// T35: Duplicate copies the row only: a new id, a "copy" name, no credential call.
#[test]
fn duplicate_no_credential_call() {
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let creds = Recording::new();
    let r = WorkerCore::new().run(Job::Duplicate(id), &mut repo, creds.as_ref());
    let Outcome::Duplicated(copy) = r.outcome else {
        panic!()
    };
    assert_ne!(copy, id);
    let p = r.list.iter().find(|p| p.id() == copy).unwrap();
    assert_eq!(p.fields().name().as_str(), "Work copy");
    assert_eq!(creds.take_log(), Vec::<String>::new());
}

/// T36 (plan fix F4): Forget removes every item of the id (any username, the cookie, an
/// orphan), never another Profile's.
#[test]
fn forget_calls() {
    let mut repo = TempRepo::new();
    let p1 = repo.seed("Work", "alice");
    let p2 = repo.seed("Home", "alice");
    let creds = Recording::new();
    creds.inner.set(p1, &u("alice"), &pw("pw")).unwrap();
    creds.inner.set(p1, &u("old"), &pw("orphan")).unwrap();
    for p in [p1, p2] {
        creds
            .inner
            .set_cookie(p, &SessionCookie::from_bytes(b"ck").unwrap())
            .unwrap();
    }
    creds.inner.set(p2, &u("alice"), &pw("pw2")).unwrap();
    let r = WorkerCore::new().run(Job::Forget(p1), &mut repo, creds.as_ref());
    assert_eq!(
        creds.take_log(),
        [
            call("delete_all", p1, None),
            call("has_password", p1, Some("alice")),
            call("has_totp", p1, None),
        ]
    );
    assert_eq!(
        r.outcome,
        Outcome::Forgot {
            id: p1,
            result: Ok(()),
            status: PasswordStatus::NotStored,
            totp: TotpStatus::NotStored,
        }
    );
    assert_eq!(stored(&creds, p1, "alice"), None);
    assert_eq!(stored(&creds, p1, "old"), None);
    assert!(creds.inner.get_cookie(p1).is_err());
    assert_eq!(stored(&creds, p2, "alice").as_deref(), Some("pw2"));
    assert!(creds.inner.get_cookie(p2).is_ok());
    // Nothing stored: Ok. Locked: the error.
    let r = WorkerCore::new().run(Job::Forget(p1), &mut repo, creds.as_ref());
    assert!(matches!(r.outcome, Outcome::Forgot { result: Ok(()), .. }));
    creds.fail("delete_all", CredentialError::Locked);
    let r = WorkerCore::new().run(Job::Forget(p2), &mut repo, creds.as_ref());
    assert!(matches!(
        r.outcome,
        Outcome::Forgot {
            result: Err(CredentialError::Locked),
            ..
        }
    ));
}

/// T37: with the Profile folder unavailable every job is read-only and touches no Keychain item.
#[test]
fn unavailable_repo() {
    let creds = Recording::new();
    let mut repo = UnavailableRepo;
    let mut core = WorkerCore::new();
    let id = ProfileId::new_v4();
    for job in [
        Job::Load,
        save(None, "W", "a", KeychainPlan::Set(pw("p"))),
        save(Some(id), "W", "a", KeychainPlan::Remove),
        Job::Duplicate(id),
        Job::Delete(id),
    ] {
        let r = core.run(job, &mut repo, creds.as_ref());
        assert_eq!(r.read_only, Some(ReadOnlyCause::Unavailable));
        assert_eq!(r.list, []);
        assert!(
            matches!(
                r.outcome,
                Outcome::Loaded
                    | Outcome::SaveRefused(StoreError::ReadOnly)
                    | Outcome::DuplicateRefused(StoreError::ReadOnly)
                    | Outcome::DeleteRefused(StoreError::ReadOnly)
            ),
            "{:?}",
            r.outcome
        );
    }
    assert_eq!(creds.take_log(), Vec::<String>::new());
}

/// T38: a real store whose file fails to load: read-only, with 001's error naming the line and
/// field only; a Save leaves the file's bytes as they were.
#[test]
fn real_store_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let text = "schema_version = 1\n[[profile]]\nid = \"3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f\"\nname = \"MarkerName\"\nusername = \"markeruser\"\nserver_url = \"http://MARKERHOST.example\"\n";
    let path = dir.path().join("profiles.toml");
    std::fs::write(&path, text).unwrap();
    let mut repo = agent::runtime::settings_worker::StoreRepo(ProfileStore::open(dir.path()));
    let creds = Recording::new();
    let mut core = WorkerCore::new();
    let r = core.run(Job::Load, &mut repo, creds.as_ref());
    let cause = r.read_only.clone().unwrap();
    let banner = ocui_core::settings_model::text::read_only_banner(&cause);
    assert!(banner.contains("server_url"), "{banner}");
    for m in ["markerhost", "markeruser", "markername"] {
        assert!(!banner.to_lowercase().contains(m), "{banner}");
    }
    let r = core.run(
        save(None, "W", "a", KeychainPlan::Set(pw("p"))),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(r.outcome, Outcome::SaveRefused(StoreError::ReadOnly));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    assert_eq!(creds.take_log(), Vec::<String>::new());
}

/// How the username goes back to `alice` in [`stale_password_retry_spares_a_live_account`].
#[derive(Clone, Copy, Debug)]
enum Back {
    /// `Move { old: bob, password: Some(secret-2) }`.
    MoveTyped,
    /// `Move { old: bob, password: None }`.
    MoveStored,
    /// `DropOld { old: bob }`, then Remember on + `Set(secret-3)` in a later Save.
    DropOldThenSet,
    /// `DropOld { old: bob }` only: no Keychain write of `alice` (Known limit 15).
    DropOldOnly,
}

/// The job after the retry heals, in [`stale_password_retry_spares_a_live_account`].
#[derive(Clone, Copy, Debug)]
enum Then {
    /// A Save of another Profile (plan `Keep`).
    SaveOther,
    /// A rename of this Profile (plan `Keep`).
    RenameSelf,
    /// A Delete of another Profile.
    DeleteOther,
    /// Forget of this Profile: the intended deletion.
    ForgetSelf,
}

/// T32b (G2, review r1 F1): a retry-list `delete(id, alice)` never removes the password of
/// `alice` once the Profile is saved with `alice` again; each way back × each later job.
#[test]
fn stale_password_retry_spares_a_live_account() {
    let backs = [
        (Back::MoveTyped, false, Some("secret-2")),
        (Back::MoveTyped, true, Some("secret-2")),
        (Back::MoveStored, false, Some("secret-1")),
        (Back::MoveStored, true, Some("secret-1")),
        (Back::DropOldThenSet, false, Some("secret-3")),
        (Back::DropOldOnly, false, Some("secret-1")),
    ];
    let thens = [
        Then::SaveOther,
        Then::RenameSelf,
        Then::DeleteOther,
        Then::ForgetSelf,
    ];
    for (back, healed_before_back, want) in backs {
        for then in thens {
            let case = format!("{back:?} healed_before_back={healed_before_back} {then:?}");
            let mut repo = TempRepo::new();
            let p = repo.seed("Work", "alice");
            let other = repo.seed("Home", "zed");
            let creds = Recording::new();
            let mut core = WorkerCore::new();
            creds.inner.set(p, &u("alice"), &pw("secret-1")).unwrap();
            creds.fail("delete", CredentialError::Other(-1));
            // Save 1: alice → bob; delete(alice) fails → kept for retry.
            core.run(
                save(
                    Some(p),
                    "Work",
                    "bob",
                    KeychainPlan::Move {
                        old: u("alice"),
                        password: None,
                    },
                ),
                &mut repo,
                creds.as_ref(),
            );
            assert_eq!(core.stale(), [StaleItem::Password(p, u("alice"))], "{case}");
            if healed_before_back {
                creds.heal();
            }
            // Save 2: back to alice.
            let plan = match back {
                Back::MoveTyped => KeychainPlan::Move {
                    old: u("bob"),
                    password: Some(pw("secret-2")),
                },
                Back::MoveStored => KeychainPlan::Move {
                    old: u("bob"),
                    password: None,
                },
                Back::DropOldThenSet | Back::DropOldOnly => KeychainPlan::DropOld { old: u("bob") },
            };
            core.run(
                save(Some(p), "Work", "alice", plan),
                &mut repo,
                creds.as_ref(),
            );
            if matches!(back, Back::DropOldThenSet) {
                core.run(
                    save(Some(p), "Work", "alice", KeychainPlan::Set(pw("secret-3"))),
                    &mut repo,
                    creds.as_ref(),
                );
            }
            assert!(
                !core.stale().contains(&StaleItem::Password(p, u("alice")))
                    || matches!(back, Back::DropOldOnly),
                "{case}: a written account stays on the retry list"
            );
            creds.heal();
            creds.take_log();
            let job = match then {
                Then::SaveOther => save(Some(other), "Home", "zed", KeychainPlan::Keep),
                Then::RenameSelf => save(Some(p), "Work Renamed", "alice", KeychainPlan::Keep),
                Then::DeleteOther => Job::Delete(other),
                Then::ForgetSelf => Job::Forget(p),
            };
            core.run(job, &mut repo, creds.as_ref());
            assert!(
                !creds.take_log().contains(&call("delete", p, Some("alice"))),
                "{case}: delete(alice) retried"
            );
            let expected = if matches!(then, Then::ForgetSelf) {
                None
            } else {
                want
            };
            assert_eq!(stored(&creds, p, "alice").as_deref(), expected, "{case}");
            assert_eq!(stored(&creds, p, "bob"), None, "{case}: the orphan of bob");
            assert_eq!(core.stale(), [], "{case}");
        }
    }
}

/// A store whose `delete` answers `Ok` but keeps listing the Profile (a test-defined repo: the
/// shape `AllOf(id)` while `id` is still listed, which 001's store never makes).
struct KeepsListing(TempRepo);

impl ProfileRepo for KeepsListing {
    fn reload(&mut self) -> Result<(), LoadError> {
        self.0.reload()
    }
    fn list(&self) -> Vec<Profile> {
        self.0.list()
    }
    fn read_only(&self) -> Option<ReadOnlyCause> {
        self.0.read_only()
    }
    fn add(&mut self, input: &ProfileInput) -> Result<ProfileId, StoreError> {
        self.0.add(input)
    }
    fn update(&mut self, id: ProfileId, input: &ProfileInput) -> Result<(), StoreError> {
        self.0.update(id, input)
    }
    fn delete(&mut self, _: ProfileId) -> Result<(), StoreError> {
        Ok(())
    }
    fn duplicate(&mut self, id: ProfileId) -> Result<ProfileId, StoreError> {
        self.0.duplicate(id)
    }
    fn add_many(&mut self, inputs: &[ProfileInput]) -> Result<Vec<ProfileId>, StoreError> {
        self.0.add_many(inputs)
    }
}

/// T32c (G2, review r1 F1 class): every retry-entry kind against a live and a gone account:
/// `Password` and `AllOf` of a listed account are taken off without a Keychain call;
/// `Cookie` is always retried (Known limit 13); gone accounts are deleted.
#[test]
fn retry_kinds_live_table() {
    // AllOf(id) while id is still listed: no delete_all, the entry is dropped.
    let mut inner = TempRepo::new();
    let p = inner.seed("Work", "alice");
    let other = inner.seed("Home", "zed");
    let mut repo = KeepsListing(inner);
    let creds = Recording::new();
    creds.inner.set(p, &u("alice"), &pw("secret-1")).unwrap();
    let mut core = WorkerCore::new();
    creds.fail("delete_all", CredentialError::Locked);
    core.run(Job::Delete(p), &mut repo, creds.as_ref());
    assert_eq!(core.stale(), [StaleItem::AllOf(p)]);
    creds.heal();
    creds.take_log();
    core.run(
        save(Some(other), "Home", "zed", KeychainPlan::Keep),
        &mut repo,
        creds.as_ref(),
    );
    assert!(!creds.take_log().contains(&call("delete_all", p, None)));
    assert_eq!(core.stale(), []);
    assert_eq!(stored(&creds, p, "alice").as_deref(), Some("secret-1"));
    // AllOf(id) of a deleted Profile: retried.
    let mut repo = TempRepo::new();
    let p = repo.seed("Work", "alice");
    let other = repo.seed("Home", "zed");
    let creds = Recording::new();
    creds.inner.set(p, &u("alice"), &pw("secret-1")).unwrap();
    let mut core = WorkerCore::new();
    creds.fail("delete_all", CredentialError::Locked);
    core.run(Job::Delete(p), &mut repo, creds.as_ref());
    creds.heal();
    creds.take_log();
    core.run(Job::Forget(other), &mut repo, creds.as_ref());
    assert_eq!(creds.take_log()[0], call("delete_all", p, None));
    assert_eq!(stored(&creds, p, "alice"), None);
    // Password(id, old) of a Profile saved with another username: retried (the orphan goes).
    let mut repo = TempRepo::new();
    let p = repo.seed("Work", "alice");
    let creds = Recording::new();
    creds.inner.set(p, &u("alice"), &pw("secret-1")).unwrap();
    let mut core = WorkerCore::new();
    creds.fail("delete", CredentialError::AccessDenied);
    creds.fail("delete_cookie", CredentialError::AccessDenied);
    core.run(
        save(
            Some(p),
            "Work",
            "bob",
            KeychainPlan::Move {
                old: u("alice"),
                password: None,
            },
        ),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(
        core.stale(),
        [StaleItem::Password(p, u("alice")), StaleItem::Cookie(p)]
    );
    creds.heal();
    creds.take_log();
    core.run(
        Job::Forget(repo.seed("Lab", "carol")),
        &mut repo,
        creds.as_ref(),
    );
    let log = creds.take_log();
    assert_eq!(
        &log[..2],
        [
            call("delete", p, Some("alice")),
            call("delete_cookie", p, None)
        ]
    );
    assert_eq!(stored(&creds, p, "alice"), None);
    assert_eq!(stored(&creds, p, "bob").as_deref(), Some("secret-1"));
    assert_eq!(core.stale(), []);
}

/// A repo defined here (task 012 T57): it lists whatever the test gives it and refuses writes.
struct ListOnly(Vec<Profile>);

impl ProfileRepo for ListOnly {
    fn reload(&mut self) -> Result<(), LoadError> {
        Ok(())
    }
    fn list(&self) -> Vec<Profile> {
        self.0.clone()
    }
    fn read_only(&self) -> Option<ReadOnlyCause> {
        None
    }
    fn add(&mut self, _: &ProfileInput) -> Result<ProfileId, StoreError> {
        Err(StoreError::ReadOnly)
    }
    fn add_many(&mut self, _: &[ProfileInput]) -> Result<Vec<ProfileId>, StoreError> {
        Err(StoreError::ReadOnly)
    }
    fn update(&mut self, _: ProfileId, _: &ProfileInput) -> Result<(), StoreError> {
        Err(StoreError::ReadOnly)
    }
    fn delete(&mut self, _: ProfileId) -> Result<(), StoreError> {
        Err(StoreError::ReadOnly)
    }
    fn duplicate(&mut self, _: ProfileId) -> Result<ProfileId, StoreError> {
        Err(StoreError::ReadOnly)
    }
}

/// T57 (task 012 G2, D5): the prompt's `set` runs only while the Profile is listed with the
/// username it was sent with; a stored item takes its retry entry off the list.
#[test]
fn store_password_checks_profile() {
    use ocui_core::password_prompt::SaveOutcome;
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let creds = Recording::new();
    let mut core = WorkerCore::new();
    // A stale `Password(id, alice)` entry: rename to bob with a failing delete of alice's item,
    // then back to alice while deletes still fail.
    creds.fail("delete", CredentialError::Other(-1));
    core.run(
        save(
            Some(id),
            "Work",
            "bob",
            KeychainPlan::DropOld { old: u("alice") },
        ),
        &mut repo,
        creds.as_ref(),
    );
    core.run(
        save(Some(id), "Work", "alice", KeychainPlan::Keep),
        &mut repo,
        creds.as_ref(),
    );
    assert!(core.stale().contains(&StaleItem::Password(id, u("alice"))));
    creds.heal();
    creds.take_log();
    // Listed with the same username → set, Stored, entry gone.
    assert_eq!(
        core.store_password(
            id,
            &u("alice"),
            &pw("PLANTED-pw-012"),
            &repo,
            creds.as_ref()
        ),
        SaveOutcome::Stored
    );
    assert_eq!(creds.take_log(), [call("set", id, Some("alice"))]);
    assert_eq!(
        stored(&creds, id, "alice").as_deref(),
        Some("PLANTED-pw-012")
    );
    assert!(!core.stale().contains(&StaleItem::Password(id, u("alice"))));
    // Username changed → Skipped, no Keychain call.
    assert_eq!(
        core.store_password(id, &u("carol"), &pw("x"), &repo, creds.as_ref()),
        SaveOutcome::Skipped
    );
    assert_eq!(creds.take_log(), Vec::<String>::new());
    // A store error → Failed.
    creds.fail("set", CredentialError::Locked);
    assert_eq!(
        core.store_password(id, &u("alice"), &pw("x"), &repo, creds.as_ref()),
        SaveOutcome::Failed(CredentialError::Locked)
    );
    creds.heal();
    // Deleted → Skipped.
    core.run(Job::Delete(id), &mut repo, creds.as_ref());
    creds.take_log();
    assert_eq!(
        core.store_password(id, &u("alice"), &pw("x"), &repo, creds.as_ref()),
        SaveOutcome::Skipped
    );
    // A repo defined here that lists nothing → Skipped; no Keychain call at all.
    let empty = ListOnly(Vec::new());
    assert_eq!(
        core.store_password(id, &u("alice"), &pw("x"), &empty, creds.as_ref()),
        SaveOutcome::Skipped
    );
    assert_eq!(creds.take_log(), Vec::<String>::new());
}

/// T60 (task 033, §13 "nothing until Import", §2 one save): reads write nothing; `Import`
/// clash-renames and calls `add_many` once; a refusal writes nothing; no Keychain call; the
/// log lines carry counts, tags and ids only.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one job sequence: two reads, an import, a refused import"
)]
fn worker_import_jobs() {
    use ocui_core::import::{ImportSource, PastedText};
    const S: &str = "PLANTED-SECRET-033";
    let mut repo = TempRepo::new();
    repo.seed("Work", "alice");
    let creds = Recording::new();
    let mut core = WorkerCore::new();
    let logs = ocui_test_support::capture_logs();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.xml");
    std::fs::write(
        &path,
        "<AnyConnectProfile><ServerList>\
         <HostEntry><HostName>Work</HostName><HostAddress>w.example.com</HostAddress></HostEntry>\
         <HostEntry><HostName>Lab</HostName><HostAddress>l.example.com</HostAddress></HostEntry>\
         </ServerList></AnyConnectProfile>",
    )
    .unwrap();
    let r = core.run(
        Job::ReadImport {
            seq: 1,
            source: ImportSource::File(path.clone()),
        },
        &mut repo,
        creds.as_ref(),
    );
    let Outcome::ImportRead {
        seq: 1,
        result: Ok(report),
    } = r.outcome
    else {
        panic!("{:?}", r.outcome)
    };
    assert_eq!(report.candidates().len(), 2);
    let r = core.run(
        Job::ReadImport {
            seq: 2,
            source: ImportSource::Text(PastedText::new(&format!(
                "openconnect --cookie={S} -u bob vpn.example.com"
            ))),
        },
        &mut repo,
        creds.as_ref(),
    );
    let Outcome::ImportRead {
        seq: 2,
        result: Ok(pasted),
    } = r.outcome
    else {
        panic!("{:?}", r.outcome)
    };
    assert!(!format!("{pasted:?}").contains(S));
    assert_eq!(
        repo.probe.take_log(),
        Vec::<String>::new(),
        "reads write nothing"
    );
    let mut inputs: Vec<ProfileInput> = report
        .candidates()
        .iter()
        .map(|c| c.input().clone())
        .collect();
    for i in &mut inputs {
        i.username = "bob".into();
    }
    let r = core.run(
        Job::Import {
            inputs: inputs.clone(),
        },
        &mut repo,
        creds.as_ref(),
    );
    let Outcome::Imported(ids) = r.outcome else {
        panic!("{:?}", r.outcome)
    };
    assert_eq!(ids.len(), 2);
    assert_eq!(repo.probe.take_log(), ["add_many(2)"]);
    let names: Vec<_> = r
        .list
        .iter()
        .map(|p| p.fields().name().as_str().to_owned())
        .collect();
    assert_eq!(names, ["Work", "Work (imported)", "Lab"]);
    let before = std::fs::read(repo.dir.path().join("profiles.toml")).unwrap();
    *repo.probe.refuse.lock().unwrap() = Some(StoreError::Io(std::io::ErrorKind::Other));
    let r = core.run(Job::Import { inputs }, &mut repo, creds.as_ref());
    assert_eq!(
        r.outcome,
        Outcome::ImportRefused(StoreError::Io(std::io::ErrorKind::Other))
    );
    assert_eq!(
        std::fs::read(repo.dir.path().join("profiles.toml")).unwrap(),
        before
    );
    assert_eq!(creds.take_log(), Vec::<String>::new(), "no Keychain call");
    let text = logs.text();
    for want in [
        "import_read",
        "source=\"file\"",
        "source=\"paste\"",
        "import_saved",
        "count=2",
        "import_refused",
    ] {
        assert!(text.contains(want), "{want} in {text}");
    }
    for id in &ids {
        assert!(text.contains(&id.to_string()));
    }
    for absent in [
        S,
        "bob",
        "Lab",
        "w.example.com",
        "vpn.example.com",
        dir.path().to_str().unwrap(),
    ] {
        assert!(!text.contains(absent), "{absent} in {text}");
    }
}

/// T61 (task 033 §13 UI thread): the real worker thread runs a read and sends its result back.
#[test]
fn import_reads_run_off_main() {
    use std::sync::{Arc, Mutex, mpsc};

    use agent::runtime::settings_worker::{SettingsWorker, WORKER_THREAD};
    use agent::runtime::{UiMsg, UiSink};
    use ocui_core::import::{ImportSource, PastedText};

    struct Sink(Mutex<mpsc::Sender<(UiMsg, Option<String>)>>);
    impl UiSink for Sink {
        fn send(&self, msg: UiMsg) -> bool {
            let name = std::thread::current().name().map(str::to_owned);
            self.0.lock().unwrap().send((msg, name)).is_ok()
        }
    }
    let (tx, rx) = mpsc::channel();
    let worker = SettingsWorker::spawn(
        Box::new(TempRepo::new()),
        Box::new(agent::runtime::settings_worker::UnavailableSettingsRepo(
            std::io::ErrorKind::NotFound,
        )),
        Recording::new(),
        Arc::new(Sink(Mutex::new(tx))),
    )
    .unwrap();
    assert!(worker.send(Job::ReadImport {
        seq: 7,
        source: ImportSource::Text(PastedText::new("openconnect vpn.example.com")),
    }));
    let (msg, thread) = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    assert_eq!(thread.as_deref(), Some(WORKER_THREAD));
    let UiMsg::SettingsDone(r) = msg else {
        panic!()
    };
    assert!(matches!(
        r.outcome,
        Outcome::ImportRead {
            seq: 7,
            result: Ok(_)
        }
    ));
    let _ = worker.finish();
}

const PIN_S: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const PIN_P: &str = "pin-sha256:cHJlc2VudGVkLWJ5LXRoZS1zZXJ2ZXItdDAxMy10c3Q=";

fn fp(s: &str) -> ocui_core::profile::Fingerprint {
    ocui_core::profile::Fingerprint::try_from(s).unwrap()
}

fn server(s: &str) -> ocui_core::profile::ServerUrl {
    ocui_core::profile::ServerUrl::try_from(s).unwrap()
}

fn pin_of(repo: &TempRepo, id: ProfileId) -> Option<String> {
    ProfileStore::open(repo.dir.path())
        .list()
        .iter()
        .find(|p| p.id() == id)
        .and_then(|p| {
            p.fields()
                .server_fingerprint()
                .map(|f| f.as_str().to_owned())
        })
}

fn pin_job(id: ProfileId, srv: &str, expected: Option<&str>, pin: &str) -> Job {
    Job::Pin {
        id,
        server: server(srv),
        expected: expected.map(fp),
        pin: fp(pin),
    }
}

/// Task 013 T24 (G2 compare-and-set): `Pinned` only while the server and the stored pin are the
/// ones the user saw; `Gone`, `Changed` and the store's refusal write nothing; no Keychain call.
#[test]
fn pin_job_rows() {
    use ocui_core::settings_model::PinRefusal;
    // Stored on first use.
    let mut repo = TempRepo::new();
    let id = repo.seed_with("Work", "alice", "vpn.example.com", None);
    let creds = Recording::new();
    let r = WorkerCore::new().run(
        pin_job(id, "vpn.example.com", None, PIN_P),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(r.outcome, Outcome::Pinned { id, pin: fp(PIN_P) });
    assert_eq!(pin_of(&repo, id).as_deref(), Some(PIN_P));
    assert_eq!(repo.probe.take_log(), [format!("update({id})")]);
    assert_eq!(creds.take_log(), Vec::<String>::new());
    // Replaced over the expected pin.
    let r = WorkerCore::new().run(
        pin_job(id, "vpn.example.com", Some(PIN_P), PIN_S),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(r.outcome, Outcome::Pinned { id, pin: fp(PIN_S) });
    assert_eq!(pin_of(&repo, id).as_deref(), Some(PIN_S));
    repo.probe.take_log();
    // Refusals: nothing written.
    let gone = ProfileId::new_v4();
    let rows: Vec<(Job, ProfileId, PinRefusal)> = vec![
        (
            pin_job(gone, "vpn.example.com", None, PIN_P),
            gone,
            PinRefusal::Gone,
        ),
        (
            pin_job(id, "other.example.com", Some(PIN_S), PIN_P),
            id,
            PinRefusal::Changed,
        ),
        (
            pin_job(id, "vpn.example.com", None, PIN_P),
            id,
            PinRefusal::Changed,
        ),
        (
            pin_job(id, "vpn.example.com", Some(PIN_P), PIN_P),
            id,
            PinRefusal::Changed,
        ),
    ];
    for (job, who, why) in rows {
        let r = WorkerCore::new().run(job, &mut repo, creds.as_ref());
        assert_eq!(r.outcome, Outcome::PinRefused { id: who, why });
        assert_eq!(pin_of(&repo, id).as_deref(), Some(PIN_S));
        assert_eq!(repo.probe.take_log(), Vec::<String>::new());
    }
    // The store refuses the update.
    *repo.probe.refuse.lock().unwrap() = Some(StoreError::Io(std::io::ErrorKind::Other));
    let r = WorkerCore::new().run(
        pin_job(id, "vpn.example.com", Some(PIN_S), PIN_P),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(
        r.outcome,
        Outcome::PinRefused {
            id,
            why: PinRefusal::Store(StoreError::Io(std::io::ErrorKind::Other))
        }
    );
    assert_eq!(pin_of(&repo, id).as_deref(), Some(PIN_S));
    // A read-only store.
    let r = WorkerCore::new().run(
        pin_job(id, "vpn.example.com", None, PIN_P),
        &mut UnavailableRepo,
        creds.as_ref(),
    );
    assert!(
        matches!(r.outcome, Outcome::PinRefused { .. }),
        "{:?}",
        r.outcome
    );
    assert_eq!(creds.take_log(), Vec::<String>::new());
}

/// Task 013 T62 (worker half): `Save` writes the pin stored when it runs (`Keep`), whatever the
/// form's input says, or `None` (`Clear`); a new Profile gets `None`.
#[test]
fn save_keeps_the_stored_pin_unless_clear() {
    let creds = Recording::new();
    for (plan, form_pin, want) in [
        (FingerprintPlan::Keep, None, Some(PIN_S)),
        (FingerprintPlan::Keep, Some(PIN_P), Some(PIN_S)),
        (FingerprintPlan::Clear, Some(PIN_S), None),
        (FingerprintPlan::Clear, None, None),
    ] {
        let mut repo = TempRepo::new();
        let id = repo.seed_with("Work", "alice", "vpn.example.com", Some(PIN_S));
        let mut i = input("Work 2", "alice");
        i.server_fingerprint = form_pin.map(Into::into);
        let r = WorkerCore::new().run(
            Job::Save {
                target: SaveTarget::Existing(id),
                input: i,
                keychain: KeychainPlan::Keep,
                fingerprint: plan,
                totp: None,
            },
            &mut repo,
            creds.as_ref(),
        );
        assert!(
            matches!(r.outcome, Outcome::Saved { .. }),
            "{:?}",
            r.outcome
        );
        assert_eq!(pin_of(&repo, id).as_deref(), want, "{plan:?} {form_pin:?}");
    }
    // A new Profile: `None`, even with a pin in the input.
    let mut repo = TempRepo::new();
    let mut i = input("New", "carol");
    i.server_fingerprint = Some(PIN_P.into());
    let r = WorkerCore::new().run(
        Job::Save {
            target: SaveTarget::New,
            input: i,
            keychain: KeychainPlan::Keep,
            fingerprint: FingerprintPlan::Keep,
            totp: None,
        },
        &mut repo,
        creds.as_ref(),
    );
    let Outcome::Saved { id, .. } = r.outcome else {
        panic!("{:?}", r.outcome)
    };
    assert_eq!(pin_of(&repo, id), None);
}

/// T40 / T47 (§8, task 020): `Forget { old }` (a Profile switched to SSO) deletes the password of
/// the old username and the Profile's TOTP secret; the Session cookie stays; `NotFound` counts as
/// done.
#[test]
fn forget_deletes_password_keeps_cookie() {
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let creds = Recording::new();
    creds.inner.set(id, &u("alice"), &pw("old")).unwrap();
    creds.inner.set_totp(id, &totp()).unwrap();
    creds
        .inner
        .set_cookie(id, &SessionCookie::from_bytes(b"ck").unwrap())
        .unwrap();
    let mut core = WorkerCore::new();
    let r = core.run(sso_forget(id, "alice"), &mut repo, creds.as_ref());
    assert_eq!(
        creds.take_log(),
        [
            call("delete", id, Some("alice")),
            call("delete_totp", id, None),
            call("has_password", id, Some("carol")),
            call("has_totp", id, None),
        ]
    );
    let Outcome::Saved { keychain, totp, .. } = r.outcome else {
        panic!("{:?}", r.outcome)
    };
    assert_eq!(keychain, KeychainOutcome::Done);
    assert_eq!(
        totp,
        TotpSave {
            status: TotpStatus::NotStored,
            failed: None
        }
    );
    assert!(creds.inner.get(id, &u("alice")).is_err());
    assert_eq!(creds.inner.has_totp(id), Ok(false));
    assert!(creds.inner.get_cookie(id).is_ok(), "the cookie stays");
    assert_eq!(
        repo.list()[0].fields().auth(),
        ocui_core::profile::Auth::Sso
    );
    let r = core.run(sso_forget(id, "alice"), &mut repo, creds.as_ref());
    assert!(matches!(
        r.outcome,
        Outcome::Saved {
            keychain: KeychainOutcome::Done,
            ..
        }
    ));
    assert_eq!(core.stale(), Vec::<StaleItem>::new());
}

/// The Save of a Profile switched to SSO (`carol` after the switch).
fn sso_forget(id: ProfileId, old: &str) -> Job {
    Job::Save {
        target: SaveTarget::Existing(id),
        input: ProfileInput {
            auth: Some("sso".into()),
            ..input("Work", "carol")
        },
        keychain: KeychainPlan::Forget { old: u(old) },
        fingerprint: FingerprintPlan::Keep,
        totp: None,
    }
}

/// T48 (§8, task 020): a failed TOTP delete of the switch to SSO is reported
/// (`Failed { RemoveTotp }`) and kept on the retry list; the next Save retries it while the
/// Profile is SSO, and drops it with no Keychain call once the Profile is saved as Password
/// again (a TOTP stored since is never deleted).
#[test]
fn forget_totp_failure_reported_and_retried_only_while_sso() {
    for e in [CredentialError::Locked, CredentialError::AccessDenied] {
        let mut repo = TempRepo::new();
        let id = repo.seed("Work", "alice");
        let creds = Recording::new();
        creds.inner.set_totp(id, &totp()).unwrap();
        creds.fail("delete_totp", e);
        let mut core = WorkerCore::new();
        let r = core.run(sso_forget(id, "alice"), &mut repo, creds.as_ref());
        let Outcome::Saved { keychain, totp, .. } = r.outcome else {
            panic!("{:?}", r.outcome)
        };
        assert_eq!(
            keychain,
            KeychainOutcome::Failed {
                op: KeychainOp::RemoveTotp,
                error: e
            }
        );
        assert_eq!(totp.status, TotpStatus::Stored);
        assert_eq!(core.stale(), [StaleItem::Totp(id)]);
        // The next Save while the Profile is SSO retries the delete.
        creds.heal();
        let _ = creds.take_log();
        let keep = Job::Save {
            target: SaveTarget::Existing(id),
            input: ProfileInput {
                auth: Some("sso".into()),
                ..input("Work", "carol")
            },
            keychain: KeychainPlan::Keep,
            fingerprint: FingerprintPlan::Keep,
            totp: None,
        };
        let _ = core.run(keep, &mut repo, creds.as_ref());
        assert_eq!(creds.take_log()[0], call("delete_totp", id, None), "{e:?}");
        assert!(core.stale().is_empty(), "{e:?}");
        assert_eq!(creds.inner.has_totp(id), Ok(false));
    }
    // Saved back as Password: that Save's retry still runs while the Profile is SSO (it fails
    // again); the next Save finds it Password and drops the entry without a Keychain call.
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let creds = Recording::new();
    creds.fail("delete_totp", CredentialError::Locked);
    let mut core = WorkerCore::new();
    let _ = core.run(sso_forget(id, "alice"), &mut repo, creds.as_ref());
    assert_eq!(core.stale(), [StaleItem::Totp(id)]);
    let _ = core.run(
        save(Some(id), "Work", "carol", KeychainPlan::Keep),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(core.stale(), [StaleItem::Totp(id)]);
    let _ = creds.take_log();
    let _ = core.run(
        save_totp(Some(id), "Work", "carol"),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(core.stale(), Vec::<StaleItem>::new());
    let log = creds.take_log();
    assert!(!log.iter().any(|c| c.starts_with("delete_totp")), "{log:?}");
    assert_eq!(creds.inner.has_totp(id), Ok(true), "the new TOTP stays");
}

// ---- Task 019 T26–T32: the TOTP secret's worker steps. ----

const TOTP_KEY: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

fn totp() -> ocui_core::totp::TotpSecret {
    ocui_core::totp::parse_input(TOTP_KEY).unwrap()
}

fn save_totp(id: Option<ProfileId>, name: &str, user: &str) -> Job {
    Job::Save {
        target: id.map_or(SaveTarget::New, SaveTarget::Existing),
        input: input(name, user),
        keychain: KeychainPlan::Keep,
        fingerprint: FingerprintPlan::Keep,
        totp: Some(totp()),
    }
}

fn totp_saved(outcome: &Outcome) -> TotpSave {
    match outcome {
        Outcome::Saved { totp, .. } => *totp,
        other => panic!("{other:?}"),
    }
}

/// T26: `Status` asks `has_password`, then `has_totp`; a `has_totp` error is `Unknown`.
#[test]
fn status_reports_totp() {
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let creds = Recording::new();
    let mut core = WorkerCore::new();
    let status = |core: &mut WorkerCore, repo: &mut TempRepo, creds: &Recording| {
        core.run(
            Job::Status {
                id,
                username: u("alice"),
            },
            repo,
            creds,
        )
        .outcome
    };
    assert_eq!(
        status(&mut core, &mut repo, &creds),
        Outcome::Status {
            id,
            status: PasswordStatus::NotStored,
            totp: TotpStatus::NotStored
        }
    );
    assert_eq!(
        creds.take_log(),
        [
            call("has_password", id, Some("alice")),
            call("has_totp", id, None)
        ]
    );
    creds.inner.set_totp(id, &totp()).unwrap();
    assert!(matches!(
        status(&mut core, &mut repo, &creds),
        Outcome::Status {
            totp: TotpStatus::Stored,
            ..
        }
    ));
    creds.fail("has_totp", CredentialError::Locked);
    assert!(matches!(
        status(&mut core, &mut repo, &creds),
        Outcome::Status {
            totp: TotpStatus::Unknown,
            ..
        }
    ));
}

/// T27: a Save with a TOTP stores it after the Profile write and the plan; a refused Profile
/// write makes no Keychain call; a failed `set_totp` is reported.
#[test]
fn save_stores_totp() {
    let mut repo = TempRepo::new();
    let creds = Recording::new();
    let mut core = WorkerCore::new();
    let r = core.run(save_totp(None, "Work", "alice"), &mut repo, creds.as_ref());
    let Outcome::Saved { id, .. } = r.outcome else {
        panic!("{:?}", r.outcome)
    };
    assert_eq!(
        creds.take_log(),
        [
            call("set_totp", id, None),
            call("has_password", id, Some("alice")),
            call("has_totp", id, None),
        ]
    );
    assert_eq!(
        totp_saved(&r.outcome),
        TotpSave {
            status: TotpStatus::Stored,
            failed: None
        }
    );
    assert_eq!(creds.inner.has_totp(id), Ok(true));
    // With a password plan: the password first, then the TOTP.
    let r = core.run(
        Job::Save {
            target: SaveTarget::Existing(id),
            input: input("Work", "alice"),
            keychain: KeychainPlan::Set(pw("p")),
            fingerprint: FingerprintPlan::Keep,
            totp: Some(totp()),
        },
        &mut repo,
        creds.as_ref(),
    );
    assert!(matches!(r.outcome, Outcome::Saved { .. }));
    assert_eq!(
        creds.take_log(),
        [
            call("set", id, Some("alice")),
            call("set_totp", id, None),
            call("has_password", id, Some("alice")),
            call("has_totp", id, None),
        ]
    );
    // A refused Profile write: no Keychain call at all.
    *repo.probe.refuse.lock().unwrap() = Some(StoreError::Io(std::io::ErrorKind::Other));
    let r = core.run(save_totp(None, "Other", "bob"), &mut repo, creds.as_ref());
    assert!(
        matches!(r.outcome, Outcome::SaveRefused(_)),
        "{:?}",
        r.outcome
    );
    assert_eq!(creds.take_log(), Vec::<String>::new());
    *repo.probe.refuse.lock().unwrap() = None;
    // `set_totp` locked: reported, the status from `has_totp`.
    let creds = Recording::new();
    creds.fail("set_totp", CredentialError::Locked);
    let r = core.run(
        save_totp(Some(id), "Work", "alice"),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(
        totp_saved(&r.outcome),
        TotpSave {
            status: TotpStatus::NotStored,
            failed: Some(CredentialError::Locked)
        }
    );
}

/// T28: `Forget` removes the TOTP item with the rest and reports `NotStored`.
#[test]
fn forget_removes_totp() {
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let creds = Recording::new();
    creds.inner.set(id, &u("alice"), &pw("p")).unwrap();
    creds.inner.set_totp(id, &totp()).unwrap();
    let r = WorkerCore::new().run(Job::Forget(id), &mut repo, creds.as_ref());
    assert_eq!(
        r.outcome,
        Outcome::Forgot {
            id,
            result: Ok(()),
            status: PasswordStatus::NotStored,
            totp: TotpStatus::NotStored,
        }
    );
    assert_eq!(creds.inner.has_totp(id), Ok(false));
    assert!(creds.inner.is_empty());
}

/// T29: `Delete` removes the Profile's TOTP and keeps another Profile's; a failed delete puts
/// `AllOf(id)` on the retry list.
#[test]
fn delete_removes_totp() {
    let mut repo = TempRepo::new();
    let a = repo.seed("Work", "alice");
    let b = repo.seed("Home", "bob");
    let creds = Recording::new();
    creds.inner.set_totp(a, &totp()).unwrap();
    creds.inner.set_totp(b, &totp()).unwrap();
    let r = WorkerCore::new().run(Job::Delete(a), &mut repo, creds.as_ref());
    assert!(matches!(
        r.outcome,
        Outcome::Deleted {
            keychain: Ok(()),
            ..
        }
    ));
    assert_eq!(creds.inner.has_totp(a), Ok(false));
    assert_eq!(creds.inner.has_totp(b), Ok(true));
    creds.fail("delete_all", CredentialError::Locked);
    let mut core = WorkerCore::new();
    let r = core.run(Job::Delete(b), &mut repo, creds.as_ref());
    assert!(matches!(
        r.outcome,
        Outcome::Deleted {
            keychain: Err(CredentialError::Locked),
            ..
        }
    ));
    assert_eq!(core.stale(), [StaleItem::AllOf(b)]);
}

/// T30: `RemoveTotp` deletes only the TOTP item; `NotFound` counts as done; other errors are
/// reported with the status `has_totp` gives.
#[test]
fn remove_totp_job() {
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let creds = Recording::new();
    creds.inner.set(id, &u("alice"), &pw("p")).unwrap();
    creds.inner.set_totp(id, &totp()).unwrap();
    let mut core = WorkerCore::new();
    let r = core.run(Job::RemoveTotp(id), &mut repo, creds.as_ref());
    assert_eq!(
        r.outcome,
        Outcome::TotpRemoved {
            id,
            result: Ok(()),
            totp: TotpStatus::NotStored
        }
    );
    assert_eq!(
        creds.take_log(),
        [call("delete_totp", id, None), call("has_totp", id, None)]
    );
    assert_eq!(stored(&creds, id, "alice").as_deref(), Some("p"));
    let r = core.run(Job::RemoveTotp(id), &mut repo, creds.as_ref());
    assert!(matches!(
        r.outcome,
        Outcome::TotpRemoved { result: Ok(()), .. }
    ));
    creds.inner.set_totp(id, &totp()).unwrap();
    creds.fail("delete_totp", CredentialError::AccessDenied);
    let r = core.run(Job::RemoveTotp(id), &mut repo, creds.as_ref());
    assert_eq!(
        r.outcome,
        Outcome::TotpRemoved {
            id,
            result: Err(CredentialError::AccessDenied),
            totp: TotpStatus::Stored
        }
    );
}

/// T31 (G5): no job of the window reads a stored TOTP secret.
#[test]
fn no_job_reads_totp() {
    use ocui_core::import::{ImportSource, PastedText};
    let mut repo = TempRepo::new();
    let id = repo.seed("Work", "alice");
    let other = repo.seed("Home", "bob");
    let creds = Recording::new();
    creds.inner.set_totp(id, &totp()).unwrap();
    creds.inner.set_totp(other, &totp()).unwrap();
    let mut core = WorkerCore::new();
    let jobs = vec![
        Job::Load,
        Job::Status {
            id,
            username: u("alice"),
        },
        save(Some(id), "Work", "alice", KeychainPlan::Set(pw("p"))),
        save_totp(Some(id), "Work", "alice"),
        Job::Save {
            target: SaveTarget::Existing(id),
            input: input("Work", "carol"),
            keychain: KeychainPlan::Move {
                old: u("alice"),
                password: None,
            },
            fingerprint: FingerprintPlan::Keep,
            totp: None,
        },
        pin_job(
            id,
            "vpn.example.com",
            None,
            "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=",
        ),
        Job::Duplicate(id),
        Job::Forget(other),
        Job::RemoveTotp(id),
        Job::ReadImport {
            seq: 1,
            source: ImportSource::Text(PastedText::new("openconnect vpn.example.com")),
        },
        Job::Import { inputs: vec![] },
        Job::Delete(id),
    ];
    for job in jobs {
        let kind = format!("{job:?}");
        let _ = core.run(job, &mut repo, creds.as_ref());
        let log = creds.take_log();
        assert!(
            !log.iter().any(|c| c.starts_with("get_totp")),
            "{kind}: {log:?}"
        );
    }
}

/// T32: a username change (`Move`, `DropOld`) keeps the TOTP item (it is per Profile).
#[test]
fn username_change_keeps_totp() {
    for plan in [
        KeychainPlan::Move {
            old: u("alice"),
            password: None,
        },
        KeychainPlan::DropOld { old: u("alice") },
    ] {
        let mut repo = TempRepo::new();
        let id = repo.seed("Work", "alice");
        let creds = Recording::new();
        creds.inner.set(id, &u("alice"), &pw("p")).unwrap();
        creds.inner.set_totp(id, &totp()).unwrap();
        let r = WorkerCore::new().run(
            save(Some(id), "Work", "bob", plan),
            &mut repo,
            creds.as_ref(),
        );
        let Outcome::Saved { totp, .. } = r.outcome else {
            panic!("{:?}", r.outcome)
        };
        assert_eq!(totp.status, TotpStatus::Stored);
        assert_eq!(creds.inner.has_totp(id), Ok(true));
    }
}

/// T33 (task 025, siblings) and T28 (task 026): `Pin` keeps a Profile's routing and DNS,
/// `Duplicate` copies them, and `Save` writes the form's.
#[test]
#[allow(clippy::too_many_lines, reason = "one flow")]
fn routing_and_dns_survive_pin_duplicate_and_save() {
    use ocui_core::profile::{DnsInput, RoutingInput, RoutingMode};
    let custom = DnsInput {
        mode: Some("custom".into()),
        servers: vec!["9.9.9.9".into(), "2620:fe::fe".into()],
        search_domains: vec!["corp.example".into()],
    };
    let dns_of = |repo: &TempRepo, id: ProfileId| {
        ProfileStore::open(repo.dir.path())
            .list()
            .iter()
            .find(|p| p.id() == id)
            .map(|p| p.fields().dns().to_input())
            .unwrap()
    };
    let only = RoutingInput {
        mode: Some("only".into()),
        include: vec!["10.0.0.0/8".into(), "2001:db8::/32".into()],
        extra: vec!["172.16.0.0/12".into()],
    };
    let routing_of = |repo: &TempRepo, id: ProfileId| {
        ProfileStore::open(repo.dir.path())
            .list()
            .iter()
            .find(|p| p.id() == id)
            .map(|p| p.fields().routing().to_input())
            .unwrap()
    };
    let mut repo = TempRepo::new();
    let id = repo.seed_input(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "alice".into(),
        routing: only.clone(),
        dns: custom.clone(),
        ..ProfileInput::default()
    });
    let creds = Recording::new();
    let r = WorkerCore::new().run(
        pin_job(id, "vpn.example.com", None, PIN_P),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(r.outcome, Outcome::Pinned { id, pin: fp(PIN_P) });
    assert_eq!(routing_of(&repo, id), only);
    assert_eq!(dns_of(&repo, id), custom);
    let r = WorkerCore::new().run(Job::Duplicate(id), &mut repo, creds.as_ref());
    let Outcome::Duplicated(copy) = r.outcome else {
        panic!("{:?}", r.outcome)
    };
    assert_eq!(routing_of(&repo, copy), only);
    assert_eq!(dns_of(&repo, copy), custom);
    let mut i = input("Work", "alice");
    i.dns = DnsInput {
        mode: Some("custom".into()),
        servers: vec!["1.1.1.1".into()],
        search_domains: Vec::new(),
    };
    i.routing = RoutingInput {
        mode: Some(RoutingMode::Server.as_str().into()),
        include: Vec::new(),
        extra: vec!["192.168.1.0/24".into()],
    };
    let r = WorkerCore::new().run(
        Job::Save {
            target: SaveTarget::Existing(id),
            input: i.clone(),
            keychain: KeychainPlan::Keep,
            fingerprint: FingerprintPlan::Keep,
            totp: None,
        },
        &mut repo,
        creds.as_ref(),
    );
    assert!(
        matches!(r.outcome, Outcome::Saved { .. }),
        "{:?}",
        r.outcome
    );
    assert_eq!(routing_of(&repo, id), i.routing);
    assert_eq!(routing_of(&repo, copy), only, "the copy is untouched");
    assert_eq!(dns_of(&repo, id), i.dns);
    assert_eq!(dns_of(&repo, copy), custom, "the copy is untouched");
}

/// T42 (task 032, sibling 013): a pin save keeps the Profile's `kill_switch` and `allow_lan`.
#[test]
fn pin_save_keeps_kill_switch_flags() {
    let mut repo = TempRepo::new();
    let id = repo.seed_input(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "alice".into(),
        kill_switch: true,
        allow_lan: true,
        ..ProfileInput::default()
    });
    let creds = Recording::new();
    let r = WorkerCore::new().run(
        pin_job(id, "vpn.example.com", None, PIN_P),
        &mut repo,
        creds.as_ref(),
    );
    assert_eq!(r.outcome, Outcome::Pinned { id, pin: fp(PIN_P) });
    let store = ProfileStore::open(repo.dir.path());
    let f = store.list().iter().find(|p| p.id() == id).unwrap().fields();
    assert!(f.kill_switch() && f.allow_lan());
    assert_eq!(pin_of(&repo, id).as_deref(), Some(PIN_P));
}
