//! The Session cookie keeper (task 008): stores and deletes a Profile's Session cookie in the
//! credential store, on its own thread.
//!
//! [`CookieKeeper::spawn`] starts one std thread named [`KEEPER_THREAD`] that takes
//! [`KeeperMsg`]s from an unbounded channel, in order, and runs every store call itself, so a
//! Keychain call never runs on the caller's thread (the UI thread or a tokio worker).
//! [`keeper_msg`] maps a Helper reply to its message by a closed table: `CookieIssued` →
//! [`KeeperMsg::Issued`]; `StateChanged` or `Status` holding `Exited { reason: CookieRejected }`
//! → [`KeeperMsg::Rejected`]; every other reply → `None` (a `Suspended` state too: a suspend for
//! sleep never deletes the cookie, task 014).
//!
//! [`KeeperCore`] holds the rules (closed table):
//!
//! - `Issued(p)` → `set_cookie(p)`, unless `p` is marked (the user disconnected it): then the
//!   cookie is dropped and counted;
//! - `UserDisconnect(p)` → mark `p`, then `delete_cookie(p)`;
//! - `UserConnect(p)` → unmark `p`;
//! - `Rejected(p)` → `delete_cookie(p)`.
//!
//! A `NotFound` from a delete is the normal "nothing stored" case. Any other store error is
//! logged as `cookie_store_failed` with the Profile id, the operation and the error kind, and
//! nothing is retried. Log lines carry ids and kinds only, never the cookie.
//!
//! Task 009 wires the callers: every user Connect sends `UserConnect` first, the Disconnect menu
//! item and Disconnect and Quit send `UserDisconnect`, and the subscription reader forwards
//! `keeper_msg(&reply)`.
//!
//! Task 020: an SSO sign-in sends `UserConnect`, then `Issued` with the cookie it read, before
//! it writes its `Connect` frame.

use std::collections::HashSet;
use std::io;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use ocui_core::credentials::{CredentialError, CredentialStore, SessionCookie};
use ocui_core::ipc::{ExitReason, Reply, TunnelState};
use ocui_core::profile::ProfileId;
#[cfg(test)]
use ocui_core::totp::TotpSecret;

/// The keeper thread's name.
pub const KEEPER_THREAD: &str = "cookie-keeper";

/// What the keeper reacts to (closed list).
#[derive(Debug, PartialEq, Eq)]
pub enum KeeperMsg {
    /// The Helper issued this cookie for `profile_id`.
    Issued {
        /// The Profile.
        profile_id: ProfileId,
        /// The cookie.
        cookie: SessionCookie,
    },
    /// The gateway rejected the cookie of `profile_id`.
    Rejected {
        /// The Profile.
        profile_id: ProfileId,
    },
    /// The user started a Connect of `profile_id`.
    UserConnect {
        /// The Profile.
        profile_id: ProfileId,
    },
    /// The user disconnected `profile_id`.
    UserDisconnect {
        /// The Profile.
        profile_id: ProfileId,
    },
}

/// The keeper message of a Helper reply; see the module docs for the closed table.
#[must_use]
pub fn keeper_msg(reply: &Reply) -> Option<KeeperMsg> {
    match reply {
        Reply::CookieIssued { profile_id, cookie } => Some(KeeperMsg::Issued {
            profile_id: *profile_id,
            cookie: cookie.clone(),
        }),
        Reply::StateChanged {
            state:
                TunnelState::Exited {
                    profile_id,
                    reason: ExitReason::CookieRejected,
                    ..
                },
        }
        | Reply::Status {
            state:
                TunnelState::Exited {
                    profile_id,
                    reason: ExitReason::CookieRejected,
                    ..
                },
            ..
        } => Some(KeeperMsg::Rejected {
            profile_id: *profile_id,
        }),
        _ => None,
    }
}

/// The keeper's rules and state, without a thread (see the module docs).
#[derive(Debug, Default)]
pub struct KeeperCore {
    marked: HashSet<ProfileId>,
    dropped: u64,
}

impl KeeperCore {
    /// An empty keeper: nothing marked.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The cookies dropped because their Profile was marked (saturating).
    #[must_use]
    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Applies `msg` to `store`.
    pub fn handle(&mut self, msg: KeeperMsg, store: &dyn CredentialStore) {
        match msg {
            KeeperMsg::Issued { profile_id, cookie } => {
                if self.marked.contains(&profile_id) {
                    self.dropped = self.dropped.saturating_add(1);
                    tracing::debug!(event = "cookie_dropped", profile_id = %profile_id);
                    return;
                }
                match store.set_cookie(profile_id, &cookie) {
                    Ok(()) => tracing::debug!(event = "cookie_stored", profile_id = %profile_id),
                    Err(e) => failed("set_cookie", profile_id, e),
                }
            }
            KeeperMsg::Rejected { profile_id } => delete(store, profile_id),
            KeeperMsg::UserConnect { profile_id } => {
                self.marked.remove(&profile_id);
            }
            KeeperMsg::UserDisconnect { profile_id } => {
                self.marked.insert(profile_id);
                delete(store, profile_id);
            }
        }
    }
}

fn delete(store: &dyn CredentialStore, profile_id: ProfileId) {
    match store.delete_cookie(profile_id) {
        Ok(()) => tracing::debug!(event = "cookie_deleted", profile_id = %profile_id),
        Err(CredentialError::NotFound) => {}
        Err(e) => failed("delete_cookie", profile_id, e),
    }
}

/// The error kind tag (closed list).
const fn kind(e: CredentialError) -> &'static str {
    match e {
        CredentialError::NotFound => "not_found",
        CredentialError::Locked => "locked",
        CredentialError::AccessDenied => "access_denied",
        CredentialError::InvalidInput(_) => "invalid_input",
        CredentialError::InvalidCookie(_) => "invalid_cookie",
        CredentialError::InvalidTotp => "invalid_totp",
        CredentialError::Other(_) => "other",
    }
}

fn failed(op: &'static str, profile_id: ProfileId, e: CredentialError) {
    tracing::warn!(event = "cookie_store_failed", op, profile_id = %profile_id, error = kind(e));
}

/// A clone of the keeper's sender: queues messages without blocking.
#[derive(Debug, Clone)]
pub struct KeeperSender(mpsc::Sender<KeeperMsg>);

impl KeeperSender {
    /// Queues `msg`; `false` when the keeper thread has ended.
    #[must_use]
    pub fn send(&self, msg: KeeperMsg) -> bool {
        self.0.send(msg).is_ok()
    }

    /// A sender with no keeper thread, and the receiving end (tests only).
    #[cfg(test)]
    pub(crate) fn test_channel() -> (Self, mpsc::Receiver<KeeperMsg>) {
        let (tx, rx) = mpsc::channel();
        (Self(tx), rx)
    }
}

/// The running keeper: a sender and its thread.
#[derive(Debug)]
pub struct CookieKeeper {
    tx: mpsc::Sender<KeeperMsg>,
    thread: JoinHandle<KeeperCore>,
}

impl CookieKeeper {
    /// Starts the keeper thread over `store`.
    ///
    /// # Errors
    /// When the OS can't start the thread.
    pub fn spawn(store: Arc<dyn CredentialStore>) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel::<KeeperMsg>();
        let thread = thread::Builder::new()
            .name(KEEPER_THREAD.to_owned())
            .spawn(move || {
                let mut core = KeeperCore::new();
                for msg in rx {
                    core.handle(msg, store.as_ref());
                }
                core
            })?;
        Ok(Self { tx, thread })
    }

    /// Queues `msg` without blocking; `false` when the keeper thread has ended.
    #[must_use]
    pub fn send(&self, msg: KeeperMsg) -> bool {
        self.tx.send(msg).is_ok()
    }

    /// A sender for another thread or task (the subscription reader, a Connect task).
    #[must_use]
    pub fn sender(&self) -> KeeperSender {
        KeeperSender(self.tx.clone())
    }

    /// Stops taking messages, lets the thread finish the queued ones and returns its state;
    /// `None` when the thread panicked. The thread ends only once every [`KeeperSender`] is
    /// dropped too, so callers drop those first.
    #[must_use]
    pub fn finish(self) -> Option<KeeperCore> {
        drop(self.tx);
        self.thread.join().ok()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use ocui_core::credentials::{MemoryCredentialStore, Password};
    use ocui_core::ipc::{ExitKind, IpcError, Teardown, TunnelError, Version};
    use ocui_core::profile::Username;
    use ocui_core::redact::ExposeSecret;

    use super::*;

    const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
    const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

    fn id(s: &str) -> ProfileId {
        ProfileId::parse(s).unwrap()
    }

    fn ck(v: &str) -> SessionCookie {
        SessionCookie::from_bytes(v.as_bytes()).unwrap()
    }

    fn issued(p: &str, v: &str) -> KeeperMsg {
        KeeperMsg::Issued {
            profile_id: id(p),
            cookie: ck(v),
        }
    }

    fn stored(s: &MemoryCredentialStore, p: &str) -> Option<String> {
        s.get_cookie(id(p))
            .ok()
            .map(|c| c.expose_secret().to_owned())
    }

    /// T18: `Issued` stores; a second replaces it (one item).
    #[test]
    fn issued_is_stored_and_replaced() {
        let s = MemoryCredentialStore::new();
        let mut k = KeeperCore::new();
        k.handle(issued(P1, "A"), &s);
        k.handle(issued(P1, "B"), &s);
        assert_eq!(stored(&s, P1).as_deref(), Some("B"));
        assert_eq!(s.len(), 1);
    }

    /// T19: the user's Disconnect and `CookieRejected` delete; nothing stored is no error.
    #[test]
    fn disconnect_and_rejected_delete() {
        let logs = ocui_test_support::capture_logs();
        let s = MemoryCredentialStore::new();
        let mut k = KeeperCore::new();
        k.handle(issued(P1, "A"), &s);
        k.handle(KeeperMsg::UserDisconnect { profile_id: id(P1) }, &s);
        assert_eq!(stored(&s, P1), None);
        k.handle(KeeperMsg::UserConnect { profile_id: id(P1) }, &s);
        k.handle(issued(P1, "B"), &s);
        k.handle(KeeperMsg::Rejected { profile_id: id(P1) }, &s);
        assert_eq!(stored(&s, P1), None);
        k.handle(KeeperMsg::Rejected { profile_id: id(P1) }, &s);
        k.handle(KeeperMsg::UserDisconnect { profile_id: id(P1) }, &s);
        assert!(
            !logs.text().contains("cookie_store_failed"),
            "{}",
            logs.text()
        );
    }

    /// T20: a cookie arriving after the user's Disconnect is dropped until the next user Connect.
    #[test]
    fn issued_after_user_disconnect_is_dropped() {
        let s = MemoryCredentialStore::new();
        let mut k = KeeperCore::new();
        k.handle(KeeperMsg::UserDisconnect { profile_id: id(P1) }, &s);
        k.handle(issued(P1, "late"), &s);
        assert_eq!(stored(&s, P1), None);
        assert_eq!(k.dropped(), 1);
        k.handle(issued(P2, "other"), &s);
        assert_eq!(stored(&s, P2).as_deref(), Some("other"));
        k.handle(KeeperMsg::UserConnect { profile_id: id(P1) }, &s);
        k.handle(issued(P1, "fresh"), &s);
        assert_eq!(stored(&s, P1).as_deref(), Some("fresh"));
        assert_eq!(k.dropped(), 1);
    }

    /// T21: an exit without `CookieRejected` maps to nothing, so the cookie stays.
    #[test]
    fn exit_without_cookie_rejected_keeps_cookie() {
        let pin = ocui_core::profile::Fingerprint::try_from(
            "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=",
        )
        .unwrap();
        for reason in [
            ExitReason::Exited {
                code_or_signal: ExitKind::Code(1),
            },
            ExitReason::Exited {
                code_or_signal: ExitKind::Signal(9),
            },
            ExitReason::AuthFailed,
            ExitReason::CertUntrusted { pin: pin.clone() },
            ExitReason::CertMismatch { pin: pin.clone() },
        ] {
            let state = TunnelState::Exited {
                profile_id: id(P1),
                reason,
                at: 1,
                was_connected: true,
            };
            assert_eq!(keeper_msg(&Reply::StateChanged { state }), None);
        }
    }

    /// Task 014 Guard 2: a `Suspended` state (stream or `Status`) maps to no keeper message, so
    /// a suspend never deletes the cookie.
    #[test]
    fn suspended_state_maps_to_no_keeper_msg() {
        let state = TunnelState::Suspended {
            profile_id: id(P1),
            at: 1,
        };
        assert_eq!(
            keeper_msg(&Reply::StateChanged {
                state: state.clone()
            }),
            None
        );
        assert_eq!(
            keeper_msg(&Reply::Status {
                state,
                kill_switch: ocui_core::killswitch::KillSwitchStatus::Inactive
            }),
            None
        );
        assert_eq!(
            keeper_msg(&Reply::Suspended {
                how: ocui_core::ipc::SuspendHow::Hangup
            }),
            None
        );
    }

    /// T22: the closed `keeper_msg` table, one row per reply shape.
    #[test]
    fn keeper_msg_closed_table() {
        let p = id(P1);
        let exited = |reason| TunnelState::Exited {
            profile_id: p,
            reason,
            at: 1,
            was_connected: true,
        };
        let states = [
            TunnelState::Idle {},
            TunnelState::Connecting { profile_id: p },
            TunnelState::Connected {
                profile_id: p,
                ip: "10.0.0.1".parse().unwrap(),
                since: 1,
            },
            TunnelState::Disconnecting {},
            exited(ExitReason::AuthFailed),
        ];
        let mut none: Vec<Reply> = vec![
            Reply::Hello {
                protocol_version: 2,
            },
            Reply::Pong {
                helper_version: Version {
                    major: 1,
                    minor: 0,
                    patch: 0,
                },
            },
            Reply::Connecting { profile_id: p },
            Reply::Disconnected {
                how: Teardown::Clean,
            },
            Reply::Refused {
                error: TunnelError::NotConnected,
            },
            Reply::Error {
                code: IpcError::Malformed,
            },
        ];
        for state in states {
            none.push(Reply::StateChanged {
                state: state.clone(),
            });
            none.push(Reply::Status {
                state,
                kill_switch: ocui_core::killswitch::KillSwitchStatus::Inactive,
            });
        }
        for reply in none {
            assert_eq!(keeper_msg(&reply), None, "{reply:?}");
        }
        for reply in [
            Reply::StateChanged {
                state: exited(ExitReason::CookieRejected),
            },
            Reply::Status {
                state: exited(ExitReason::CookieRejected),
                kill_switch: ocui_core::killswitch::KillSwitchStatus::Inactive,
            },
        ] {
            assert_eq!(
                keeper_msg(&reply),
                Some(KeeperMsg::Rejected { profile_id: p })
            );
        }
        assert_eq!(
            keeper_msg(&Reply::CookieIssued {
                profile_id: p,
                cookie: ck("v"),
            }),
            Some(issued(P1, "v"))
        );
    }

    /// Review r1 finding 2: `KeeperMsg::Issued`'s `Debug` hides the cookie.
    #[test]
    fn keeper_msg_debug_redacts() {
        let m = issued(P1, "PLANTED-km-ck");
        for text in [format!("{m:?}"), format!("{m:#?}")] {
            assert!(!text.contains("PLANTED"), "{text}");
            assert!(text.contains("SessionCookie([REDACTED])"), "{text}");
        }
    }

    /// A store that records the thread each cookie call runs on.
    #[derive(Default)]
    struct ThreadRecorder {
        inner: MemoryCredentialStore,
        threads: Mutex<Vec<Option<String>>>,
    }

    impl ThreadRecorder {
        fn note(&self) {
            self.threads
                .lock()
                .unwrap()
                .push(std::thread::current().name().map(str::to_owned));
        }
    }

    impl CredentialStore for ThreadRecorder {
        fn has_password(&self, i: ProfileId, u: &Username) -> Result<bool, CredentialError> {
            ocui_core::credentials::has_password_by_get(self, i, u)
        }
        fn get(&self, i: ProfileId, u: &Username) -> Result<Password, CredentialError> {
            self.inner.get(i, u)
        }
        fn set(&self, i: ProfileId, u: &Username, p: &Password) -> Result<(), CredentialError> {
            self.inner.set(i, u, p)
        }
        fn delete(&self, i: ProfileId, u: &Username) -> Result<(), CredentialError> {
            self.inner.delete(i, u)
        }
        fn delete_all_for_profile(&self, i: ProfileId) -> Result<usize, CredentialError> {
            self.inner.delete_all_for_profile(i)
        }
        fn delete_all_items(&self) -> Result<usize, CredentialError> {
            self.inner.delete_all_items()
        }
        fn get_cookie(&self, i: ProfileId) -> Result<SessionCookie, CredentialError> {
            self.note();
            self.inner.get_cookie(i)
        }
        fn set_cookie(&self, i: ProfileId, c: &SessionCookie) -> Result<(), CredentialError> {
            self.note();
            self.inner.set_cookie(i, c)
        }
        fn delete_cookie(&self, i: ProfileId) -> Result<(), CredentialError> {
            self.note();
            self.inner.delete_cookie(i)
        }
        fn get_totp(&self, i: ProfileId) -> Result<TotpSecret, CredentialError> {
            self.inner.get_totp(i)
        }
        fn set_totp(&self, i: ProfileId, t: &TotpSecret) -> Result<(), CredentialError> {
            self.inner.set_totp(i, t)
        }
        fn delete_totp(&self, i: ProfileId) -> Result<(), CredentialError> {
            self.inner.delete_totp(i)
        }
        fn has_totp(&self, i: ProfileId) -> Result<bool, CredentialError> {
            self.inner.has_totp(i)
        }
    }

    /// T17: every store call runs on the keeper thread, never the sender's.
    #[test]
    fn keeper_writes_off_the_calling_thread() {
        let store = Arc::new(ThreadRecorder::default());
        let keeper = CookieKeeper::spawn(Arc::clone(&store) as Arc<dyn CredentialStore>).unwrap();
        assert!(keeper.send(issued(P1, "A")));
        assert!(keeper.send(KeeperMsg::UserDisconnect { profile_id: id(P1) }));
        assert!(keeper.send(issued(P1, "late")));
        let core = keeper.finish().unwrap();
        assert_eq!(core.dropped(), 1);
        let threads = store.threads.lock().unwrap().clone();
        assert_eq!(threads, vec![Some(KEEPER_THREAD.to_owned()); 2]);
        assert_ne!(std::thread::current().name(), Some(KEEPER_THREAD));
        assert_eq!(
            store.inner.get_cookie(id(P1)),
            Err(CredentialError::NotFound)
        );
    }

    /// A store whose cookie calls all fail with one error.
    struct Failing(CredentialError);

    impl CredentialStore for Failing {
        fn has_password(&self, i: ProfileId, u: &Username) -> Result<bool, CredentialError> {
            ocui_core::credentials::has_password_by_get(self, i, u)
        }
        fn get(&self, _: ProfileId, _: &Username) -> Result<Password, CredentialError> {
            Err(self.0)
        }
        fn set(&self, _: ProfileId, _: &Username, _: &Password) -> Result<(), CredentialError> {
            Err(self.0)
        }
        fn delete(&self, _: ProfileId, _: &Username) -> Result<(), CredentialError> {
            Err(self.0)
        }
        fn delete_all_for_profile(&self, _: ProfileId) -> Result<usize, CredentialError> {
            Err(self.0)
        }
        fn delete_all_items(&self) -> Result<usize, CredentialError> {
            Err(self.0)
        }
        fn get_cookie(&self, _: ProfileId) -> Result<SessionCookie, CredentialError> {
            Err(self.0)
        }
        fn set_cookie(&self, _: ProfileId, _: &SessionCookie) -> Result<(), CredentialError> {
            Err(self.0)
        }
        fn delete_cookie(&self, _: ProfileId) -> Result<(), CredentialError> {
            Err(self.0)
        }
        fn get_totp(&self, _: ProfileId) -> Result<TotpSecret, CredentialError> {
            Err(self.0)
        }
        fn set_totp(&self, _: ProfileId, _: &TotpSecret) -> Result<(), CredentialError> {
            Err(self.0)
        }
        fn delete_totp(&self, _: ProfileId) -> Result<(), CredentialError> {
            Err(self.0)
        }
        fn has_totp(&self, _: ProfileId) -> Result<bool, CredentialError> {
            Err(self.0)
        }
    }

    /// Store errors are logged by kind and Profile id only (T27 Agent side).
    #[test]
    fn store_errors_log_kind_and_id_only() {
        let logs = ocui_test_support::capture_logs();
        let mut k = KeeperCore::new();
        k.handle(
            issued(P1, "PLANTED-cookie-k1"),
            &Failing(CredentialError::Locked),
        );
        k.handle(
            KeeperMsg::Rejected { profile_id: id(P1) },
            &Failing(CredentialError::Other(-5)),
        );
        let text = logs.text();
        assert!(
            text.contains("event=\"cookie_store_failed\" op=\"set_cookie\""),
            "{text}"
        );
        assert!(text.contains("error=\"locked\""), "{text}");
        assert!(text.contains("op=\"delete_cookie\""), "{text}");
        assert!(text.contains(P1), "{text}");
        assert!(!text.contains("PLANTED"), "{text}");
    }
}
