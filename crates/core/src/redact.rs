//! The types that keep secrets and personal data out of logs, error messages and panic text.
//!
//! - Secrets (the VPN password, TOTP secret, Session cookie) are held as [`SecretString`] /
//!   [`SecretBox`]: their `Debug` prints `SecretBox<…>([REDACTED])` and they have no `Display`,
//!   so `%secret` doesn't compile:
//!
//! ```compile_fail
//! use ocui_core::redact::SecretString;
//! let secret = SecretString::from("hunter2".to_owned());
//! tracing::info!(password = %secret);
//! ```
//!
//! while the same line with `?` compiles and logs `[REDACTED]`:
//!
//! ```
//! use ocui_core::redact::SecretString;
//! let secret = SecretString::from("hunter2".to_owned());
//! tracing::info!(password = ?secret);
//! assert_eq!(format!("{secret:?}"), "SecretBox<str>([REDACTED])");
//! ```
//!
//! - Personal data (a user name, a server name) is logged only as [`Redacted<T>`], whose
//!   `Debug` (`{:?}`, `{:#?}`) and `Display` print `[redacted]` for every `T`.
//!
//! Redaction is by type: a secret held in a plain `String`, or one read with
//! [`ExposeSecret::expose_secret`] at a log site, is not redacted (task 003 Known limit 1).

use std::fmt;

pub use secrecy::zeroize::{Zeroize, Zeroizing};
pub use secrecy::{ExposeSecret, SecretBox, SecretString};

/// A value that is never printed: its `Debug` (`{:?}`, `{:#?}`) and `Display` write
/// `[redacted]`. The value is private and has no accessor, so nothing reads it back out.
pub struct Redacted<T>(T);

impl<T> Redacted<T> {
    /// Wraps `value` for logging.
    #[must_use]
    pub fn new(value: T) -> Self {
        Redacted(value)
    }
}

impl<T> From<T> for Redacted<T> {
    fn from(value: T) -> Self {
        Redacted(value)
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ocui_test_support::capture_logs;
    use std::error::Error;

    pub(crate) const SECRET: &str = "PLANTED-SECRET-7f3a";
    pub(crate) const USER: &str = "planted.user@example.test";

    #[derive(Debug)]
    pub(crate) struct Creds {
        #[allow(dead_code, reason = "read only through Debug")]
        user: Redacted<String>,
        #[allow(dead_code, reason = "read only through Debug")]
        password: SecretString,
    }

    pub(crate) fn creds() -> Creds {
        Creds {
            user: Redacted::new(USER.to_owned()),
            password: SecretString::from(SECRET.to_owned()),
        }
    }

    #[derive(Debug, thiserror::Error)]
    #[error("auth failed for {0:?}")]
    pub(crate) struct AuthError(SecretString);

    #[derive(Debug, thiserror::Error)]
    #[error("auth failed for {0:?}")]
    pub(crate) struct Inner(SecretString);

    #[derive(Debug, thiserror::Error)]
    #[error("connect failed")]
    pub(crate) struct Outer(#[source] Inner);

    #[derive(Debug)]
    #[allow(dead_code, reason = "read only through Debug")]
    pub(crate) enum ConnectError {
        Auth(SecretString),
        Timeout,
    }

    fn secret() -> SecretString {
        SecretString::from(SECRET.to_owned())
    }

    macro_rules! at_all_levels {
        ($($arg:tt)+) => {
            tracing::trace!($($arg)+);
            tracing::debug!($($arg)+);
            tracing::info!($($arg)+);
            tracing::warn!($($arg)+);
            tracing::error!($($arg)+);
        };
    }

    /// One refused shape: its tag, how to emit it (at every level), the redaction marker that
    /// must appear, and how many events it emits.
    pub(crate) struct Shape {
        pub(crate) name: &'static str,
        pub(crate) emit: fn(),
        pub(crate) marker: &'static str,
        pub(crate) events: usize,
    }

    /// The §8b refused shapes, each emitted at trace, debug, info, warn and error.
    #[allow(clippy::too_many_lines, reason = "one flat table of shapes")]
    pub(crate) fn shapes() -> Vec<Shape> {
        vec![
            Shape {
                name: "field_debug",
                emit: || {
                    let s = secret();
                    at_all_levels!(shape = "field_debug", password = ?s);
                },
                marker: "[REDACTED]",
                events: 5,
            },
            Shape {
                name: "message_struct",
                emit: || {
                    let c = creds();
                    at_all_levels!(shape = "message_struct", "{:?}", c);
                },
                marker: "[REDACTED]",
                events: 5,
            },
            Shape {
                name: "field_struct",
                emit: || {
                    let c = creds();
                    at_all_levels!(shape = "field_struct", creds = ?c);
                },
                marker: "[redacted]",
                events: 5,
            },
            Shape {
                name: "error_display",
                emit: || {
                    let e = AuthError(secret());
                    at_all_levels!(shape = "error_display", error = %e);
                },
                marker: "[REDACTED]",
                events: 5,
            },
            Shape {
                name: "redacted_debug",
                emit: || {
                    let u = Redacted::new(USER);
                    at_all_levels!(shape = "redacted_debug", user = ?u);
                },
                marker: "[redacted]",
                events: 5,
            },
            Shape {
                name: "redacted_display",
                emit: || {
                    let u = Redacted::new(USER);
                    at_all_levels!(shape = "redacted_display", user = %u);
                },
                marker: "[redacted]",
                events: 5,
            },
            Shape {
                name: "redacted_alternate",
                emit: || {
                    let u = Redacted::new(USER.to_owned());
                    at_all_levels!(shape = "redacted_alternate", "{:#?}", u);
                },
                marker: "[redacted]",
                events: 5,
            },
            Shape {
                name: "chain_debug",
                emit: || {
                    let outer = Outer(Inner(secret()));
                    at_all_levels!(shape = "chain_debug", error = ?outer);
                },
                marker: "[REDACTED]",
                events: 5,
            },
            Shape {
                name: "chain_display",
                emit: || {
                    let outer = Outer(Inner(secret()));
                    at_all_levels!(shape = "chain_display", error = %outer);
                },
                marker: "connect failed",
                events: 5,
            },
            Shape {
                name: "chain_walk",
                emit: || {
                    let outer = Outer(Inner(secret()));
                    let chain = std::iter::successors(Some(&outer as &dyn Error), |e| {
                        let e: &dyn Error = *e;
                        e.source()
                    });
                    for e in chain {
                        at_all_levels!(shape = "chain_walk", error = %e);
                    }
                },
                marker: "auth failed for SecretBox<str>([REDACTED])",
                events: 10,
            },
            Shape {
                name: "chain_alternate",
                emit: || {
                    let outer = Outer(Inner(secret()));
                    at_all_levels!(shape = "chain_alternate", "{:#?}", outer);
                },
                marker: "[REDACTED]",
                events: 5,
            },
            Shape {
                name: "error_enum_alternate",
                emit: || {
                    let errs = [ConnectError::Auth(secret()), ConnectError::Timeout];
                    at_all_levels!(shape = "error_enum_alternate", "{:#?}", errs);
                },
                marker: "[REDACTED]",
                events: 5,
            },
        ]
    }

    #[test]
    fn refused_shapes_table() {
        for shape in shapes() {
            let logs = capture_logs();
            (shape.emit)();
            let text = logs.text();
            let tag = format!("shape=\"{}\"", shape.name);
            assert_eq!(
                text.matches(&tag).count(),
                shape.events,
                "{}: {text}",
                shape.name
            );
            for level in ["TRACE", "DEBUG", "INFO", "WARN", "ERROR"] {
                assert!(
                    text.contains(level),
                    "{}: no {level} line: {text}",
                    shape.name
                );
            }
            assert!(text.contains(shape.marker), "{}: {text}", shape.name);
            assert!(!text.contains(SECRET), "{}: {text}", shape.name);
            assert!(!text.contains(USER), "{}: {text}", shape.name);
        }
    }

    #[test]
    fn struct_debug_shows_both_markers() {
        let text = format!("{:?} {:#?}", creds(), creds());
        assert_eq!(text.matches("[REDACTED]").count(), 2, "{text}");
        assert_eq!(text.matches("[redacted]").count(), 2, "{text}");
        assert!(!text.contains(SECRET) && !text.contains(USER), "{text}");
    }

    #[test]
    fn panic_message_of_struct_with_secret() {
        let c = creds();
        let payload = std::panic::catch_unwind(|| panic!("{c:?}")).unwrap_err();
        let msg = payload.downcast::<String>().unwrap();
        assert!(
            msg.contains("[REDACTED]") && msg.contains("[redacted]"),
            "{msg}"
        );
        assert!(!msg.contains(SECRET) && !msg.contains(USER), "{msg}");
    }

    struct Planted(&'static str);
    impl fmt::Debug for Planted {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }
    impl fmt::Display for Planted {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }

    struct PlantedZ(String);
    impl fmt::Debug for PlantedZ {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.0)
        }
    }
    impl secrecy::zeroize::Zeroize for PlantedZ {
        fn zeroize(&mut self) {
            self.0.zeroize();
        }
    }

    #[test]
    fn unknown_types_are_redacted() {
        assert_eq!(
            format!("{:?}", Planted(USER)),
            USER,
            "control: Planted prints"
        );
        let r = Redacted::new(Planted(USER));
        assert_eq!(format!("{r:?}"), "[redacted]");
        assert_eq!(format!("{r:#?}"), "[redacted]");
        assert_eq!(format!("{r}"), "[redacted]");
        let r: Redacted<Planted> = Planted(USER).into();
        assert_eq!(format!("{r}"), "[redacted]");
        let s = SecretBox::new(Box::new(PlantedZ(SECRET.to_owned())));
        let text = format!("{s:?} {s:#?}");
        assert!(text.contains("[REDACTED]"), "{text}");
        assert!(!text.contains(SECRET), "{text}");
        assert_eq!(s.expose_secret().0, SECRET, "the value is still held");
    }
}
