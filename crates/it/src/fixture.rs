//! The fixture user, read at run time from `tests/it/ocserv/it-user.env` (the only copy of the
//! fixture password; gitleaks allows it at that one path). The password never appears in Rust
//! source and is held as a `SecretString`.
//!
//! Accepted file (closed grammar): exactly the two lines `IT_USER=it-user` and
//! `IT_PASSWORD=<24 characters of A-Za-z0-9>`, in either order, each once; the Dockerfile's
//! `RUN . /tmp/it-user.env && printf … $IT_PASSWORD …` line needs no quoting because of that
//! charset. Errors carry the line number and the rule, never a value. G6
//! (`scripts/lib/dockerfile-pins.mjs` `fixtureErrors`, run by `make test`) applies this rule
//! to the file too, and also refuses a CR.

use std::path::PathBuf;

use ocui_core::credentials::Password;
use ocui_core::ipc::WirePassword;
use ocui_core::redact::{ExposeSecret, SecretString};

/// The fixture user name.
pub const USER: &str = "it-user";
/// The fixture password's length.
pub const PASSWORD_LEN: usize = 24;

/// Why the fixture file was refused (closed list; no variant holds a value from the file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureError {
    /// The file could not be read.
    Unreadable,
    /// A line is not `KEY=value` with a known key (its 1-based number).
    UnknownLine(usize),
    /// A key appears twice (the line number of the second).
    Duplicate(usize),
    /// `IT_USER` is not `it-user`.
    WrongUser,
    /// `IT_PASSWORD` is not 24 characters of `A-Za-z0-9`.
    BadPassword,
    /// A key is missing.
    Missing(&'static str),
}

/// The fixture password.
pub struct Fixture {
    password: SecretString,
}

impl std::fmt::Debug for Fixture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fixture([REDACTED])")
    }
}

/// Parses the file's text.
///
/// # Errors
/// [`FixtureError`].
pub fn parse(text: &str) -> Result<Fixture, FixtureError> {
    let mut user = None;
    let mut password: Option<SecretString> = None;
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        match line.split_once('=') {
            Some(("IT_USER", v)) => {
                if user.replace(v == USER).is_some() {
                    return Err(FixtureError::Duplicate(n));
                }
            }
            Some(("IT_PASSWORD", v)) => {
                let ok = v.len() == PASSWORD_LEN && v.bytes().all(|b| b.is_ascii_alphanumeric());
                if !ok {
                    return Err(FixtureError::BadPassword);
                }
                if password.replace(SecretString::from(v.to_owned())).is_some() {
                    return Err(FixtureError::Duplicate(n));
                }
            }
            _ => return Err(FixtureError::UnknownLine(n)),
        }
    }
    match (user, password) {
        (None, _) => Err(FixtureError::Missing("IT_USER")),
        (_, None) => Err(FixtureError::Missing("IT_PASSWORD")),
        (Some(false), _) => Err(FixtureError::WrongUser),
        (Some(true), Some(password)) => Ok(Fixture { password }),
    }
}

/// The file's path: `tests/it/ocserv/it-user.env` in this checkout.
#[must_use]
pub fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/it/ocserv/it-user.env")
}

/// Reads and parses [`path`].
///
/// # Errors
/// [`FixtureError`].
pub fn load() -> Result<Fixture, FixtureError> {
    let text = std::fs::read_to_string(path()).map_err(|_| FixtureError::Unreadable)?;
    parse(&text)
}

impl Fixture {
    /// The password as a `Connect` carries it.
    ///
    /// # Errors
    /// `Password::parse`'s refusal (not reached: 24 alphanumerics pass its rule).
    pub fn password(&self) -> Result<WirePassword, ocui_core::credentials::CredentialError> {
        WirePassword::parse(SecretString::from(self.password.expose_secret().to_owned()))
    }

    /// A wrong password: the fixture password with `-wrong` appended.
    ///
    /// # Errors
    /// As [`Fixture::password`].
    pub fn wrong_password(&self) -> Result<WirePassword, ocui_core::credentials::CredentialError> {
        let wrong = format!("{}-wrong", self.password.expose_secret());
        Password::parse(SecretString::from(wrong)).map(WirePassword::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PW: &str = "Abcdefghijklmnopqrstuv12";

    fn text(lines: &[&str]) -> String {
        lines.iter().fold(String::new(), |acc, l| acc + l + "\n")
    }

    #[test]
    fn the_two_keys_pass_in_either_order() {
        let pw = format!("IT_PASSWORD={PW}");
        assert!(parse(&text(&["IT_USER=it-user", &pw])).is_ok());
        assert!(parse(&text(&[&pw, "IT_USER=it-user"])).is_ok());
    }

    #[test]
    fn the_real_fixture_file_parses() {
        assert!(load().is_ok());
    }

    #[test]
    fn refused_files() {
        let pw = format!("IT_PASSWORD={PW}");
        let cases: Vec<(String, FixtureError)> = vec![
            (
                text(&["IT_USER=it-user"]),
                FixtureError::Missing("IT_PASSWORD"),
            ),
            (text(&[&pw]), FixtureError::Missing("IT_USER")),
            (
                text(&["IT_USER=it-user", "IT_USER=it-user", &pw]),
                FixtureError::Duplicate(2),
            ),
            (
                text(&["IT_USER=it-user", &pw, &pw]),
                FixtureError::Duplicate(3),
            ),
            (
                text(&["IT_USER=it-user", &pw, "IT_OTHER=x"]),
                FixtureError::UnknownLine(3),
            ),
            (
                text(&["IT_USER=it-user", &pw, ""]),
                FixtureError::UnknownLine(3),
            ),
            (
                text(&["IT_USER=it-user", &pw, "junk"]),
                FixtureError::UnknownLine(3),
            ),
            (text(&["IT_USER=someone", &pw]), FixtureError::WrongUser),
        ];
        for (input, want) in cases {
            assert_eq!(parse(&input).err(), Some(want), "{want:?}");
        }
    }

    #[test]
    fn passwords_outside_24_alphanumerics_are_refused() {
        for bad in [
            &PW[..23],
            &format!("{PW}x"),
            "Abcdefghijklmnopqrstu 12",
            "Abcdefghijklmnopqrstu$12",
            "",
        ] {
            let input = text(&["IT_USER=it-user", &format!("IT_PASSWORD={bad}")]);
            assert_eq!(
                parse(&input).err(),
                Some(FixtureError::BadPassword),
                "len {}",
                bad.len()
            );
        }
    }

    #[test]
    fn debug_redacts_the_password() {
        let f = parse(&text(&["IT_USER=it-user", &format!("IT_PASSWORD={PW}")])).unwrap();
        assert_eq!(format!("{f:?}"), "Fixture([REDACTED])");
        assert!(!format!("{:?}", f.password().unwrap()).contains(PW));
        assert!(!format!("{:?}", f.wrong_password().unwrap()).contains(PW));
    }
}
