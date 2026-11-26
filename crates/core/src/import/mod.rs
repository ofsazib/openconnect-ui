//! Profile import (task 033): two parsers that turn outside input into candidate Profiles plus a
//! list of what was not imported, with the reason.
//!
//! - [`xml::parse_anyconnect`] reads a Cisco `AnyConnect` profile file (`AnyConnectProfile` →
//!   `ServerList` → `HostEntry` → `HostName` / `HostAddress` / `UserGroup`).
//! - [`cmdline::parse_command_line`] reads one pasted `openconnect` command line.
//! - [`files`] (Unix) reads a chosen file or the two Cisco profile folders.
//!
//! Neither parser opens a file, a socket or a process: they take bytes or text and return a
//! [`ImportReport`] or a whole-input refusal ([`ImportError`]). Each candidate has passed
//! [`check_candidate`] (001's own field types); `Import` validates again through
//! [`crate::profile::ProfileStore::add_many`]. No type here prints an input value through
//! `Debug`.

pub mod check;
pub mod cmdline;
#[cfg(unix)]
pub mod files;
mod names;
pub mod usergroup;
pub mod xml;

use std::fmt;
use std::io;
use std::path::PathBuf;

use secrecy::{ExposeSecret, SecretString};

pub use check::check_candidate;
pub use names::import_names;

use crate::profile::{FieldError, MAX_PROFILES, ProfileInput};

/// The largest `AnyConnect` XML file read, in bytes (1 MiB).
pub const MAX_XML_BYTES: usize = 1_048_576;
/// The most `HostEntry` elements one file may hold.
pub const MAX_HOST_ENTRIES: usize = 100;
/// The deepest element nesting an XML file may have (the root is depth 1).
pub const MAX_XML_DEPTH: usize = 32;
/// The largest pasted command line, in bytes.
pub const MAX_PASTE_BYTES: usize = 4096;
/// The most `Not imported` rows a report keeps; the rest become one [`Item::More`] row.
pub const MAX_NOT_IMPORTED: usize = 200;
/// The most chars of input text shown in one `Not imported` row.
pub const MAX_SHOWN_CHARS: usize = 64;
/// The most `.xml` files read from one Cisco profile folder.
pub const MAX_DIR_FILES: usize = 32;
/// The folders `Find AnyConnect profiles` reads (closed list).
pub const CISCO_PROFILE_DIRS: [&str; 2] = [
    "/opt/cisco/secureclient/vpn/profile",
    "/opt/cisco/anyconnect/profile",
];

/// Text from the input shown in the sheet: control characters replaced by U+FFFD, cut to
/// [`MAX_SHOWN_CHARS`] chars. `Debug` prints its length only.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Shown(String);

impl Shown {
    /// The shown form of `text`.
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self(
            text.chars()
                .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
                .take(MAX_SHOWN_CHARS)
                .collect(),
        )
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Shown({} chars)", self.0.chars().count())
    }
}

/// The name of a command-line option that was not imported (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlagName {
    /// An option of openconnect's table: its long name (no input text).
    Known(&'static str),
    /// An option outside the table whose name is `--[a-z0-9][a-z0-9-]*` or `-[A-Za-z0-9]`.
    Unknown(Shown),
    /// Any other option name (shown as `an unrecognised option`).
    Unrecognised,
}

impl FlagName {
    /// The name as shown.
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Known(name) => name,
            Self::Unknown(name) => name.as_str(),
            Self::Unrecognised => "an unrecognised option",
        }
    }
}

/// What a `Not imported` row is about (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// An element of the profile outside `ServerList` / `HostEntry`.
    Element(Shown),
    /// A child element of a host entry (the entry's name, the element's name).
    EntryElement {
        /// The entry (its `HostName`, else its `HostAddress`).
        entry: Shown,
        /// The element.
        element: Shown,
    },
    /// A whole host entry.
    Entry(Shown),
    /// A command-line option.
    Flag(FlagName),
    /// The pasted command line's one candidate.
    CommandLine,
    /// A file of a Cisco profile folder (its file name).
    File(Shown),
    /// This many more rows were dropped ([`MAX_NOT_IMPORTED`]).
    More(usize),
}

/// Why it was not imported (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The element is not one the import maps.
    UnsupportedElement,
    /// The option is not one the import maps.
    UnsupportedOption,
    /// The option carries a secret or a script; secrets are never imported.
    SecretOption,
    /// `--servercert` held a value other than `pin-sha256:…`.
    NotPinSha256,
    /// The option or element had no value.
    MissingValue,
    /// The option was given again later; the last one is imported.
    Overridden,
    /// The server already has a URL path, so the user group is not added.
    ServerHasPath,
    /// The element appears twice in its host entry; the entry is not imported.
    RepeatedElement,
    /// The element holds another element; the entry is not imported.
    NestedElement,
    /// 001 refused this field.
    Invalid(FieldError),
    /// The same as an earlier entry.
    Duplicate,
    /// More than 100 candidates.
    OverCap,
    /// The file was refused as a whole.
    FileRefused(ImportError),
}

/// One `Not imported` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotImported {
    /// What.
    pub item: Item,
    /// Why.
    pub why: Why,
}

/// A whole-input refusal (closed list). No variant holds input text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ImportError {
    /// The input is over its size limit.
    #[error("too large")]
    TooLarge,
    /// The file is not UTF-8.
    #[error("not UTF-8")]
    NotUtf8,
    /// The file has a DTD (`<!DOCTYPE …>`).
    #[error("has a DTD")]
    Dtd,
    /// The file uses an entity other than the five predefined ones or a character reference.
    #[error("uses an entity")]
    Entity,
    /// The file has a processing instruction (an external reference).
    #[error("has an external reference")]
    ExternalReference,
    /// Elements nest deeper than [`MAX_XML_DEPTH`].
    #[error("nested too deeply")]
    TooDeep,
    /// More than [`MAX_HOST_ENTRIES`] host entries.
    #[error("too many host entries")]
    TooManyEntries,
    /// The root element is not `AnyConnectProfile`.
    #[error("not an AnyConnect profile")]
    NotAnyConnectProfile,
    /// The XML is not well formed.
    #[error("malformed XML")]
    Malformed,
    /// The pasted text holds a control character other than tab and line breaks.
    #[error("control character")]
    ControlChar,
    /// A quote is not closed.
    #[error("missing closing quote")]
    MissingQuote,
    /// Nothing was pasted.
    #[error("empty")]
    Empty,
    /// The command line names no server.
    #[error("no server")]
    NoServer,
    /// The command line names more than one server.
    #[error("more than one server")]
    MoreThanOneServer,
    /// The line does not start with `openconnect` (optionally after one `sudo`).
    #[error("not an openconnect command")]
    NotOpenconnectCommand,
    /// The line holds a pipe, redirection or command separator.
    #[error("shell syntax")]
    ShellSyntax,
    /// The path is not a regular file.
    #[error("not a regular file")]
    NotRegularFile,
    /// The file could not be read.
    #[error("cannot read the file ({0})")]
    Io(io::ErrorKind),
    /// No `.xml` file in either Cisco profile folder.
    #[error("no AnyConnect profiles found")]
    NoCiscoProfiles,
}

impl ImportError {
    /// A stable tag for log lines (closed table).
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::TooLarge => "too_large",
            Self::NotUtf8 => "not_utf8",
            Self::Dtd => "dtd",
            Self::Entity => "entity",
            Self::ExternalReference => "external_reference",
            Self::TooDeep => "too_deep",
            Self::TooManyEntries => "too_many_entries",
            Self::NotAnyConnectProfile => "not_anyconnect_profile",
            Self::Malformed => "malformed",
            Self::ControlChar => "control_char",
            Self::MissingQuote => "missing_quote",
            Self::Empty => "empty",
            Self::NoServer => "no_server",
            Self::MoreThanOneServer => "more_than_one_server",
            Self::NotOpenconnectCommand => "not_openconnect_command",
            Self::ShellSyntax => "shell_syntax",
            Self::NotRegularFile => "not_regular_file",
            Self::Io(_) => "io",
            Self::NoCiscoProfiles => "no_cisco_profiles",
        }
    }
}

/// A candidate Profile: raw input that passed [`check_candidate`]. `username` is `""` when the
/// source gave none. `Debug` goes through [`ProfileInput`]'s redacted `Debug`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    input: ProfileInput,
}

impl Candidate {
    /// The input.
    #[must_use]
    pub const fn input(&self) -> &ProfileInput {
        &self.input
    }

    /// Whether the source gave a username.
    #[must_use]
    pub fn has_username(&self) -> bool {
        !self.input.username.is_empty()
    }
}

/// What a read found: the candidates and the `Not imported` rows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    candidates: Vec<Candidate>,
    not_imported: Vec<NotImported>,
}

impl ImportReport {
    /// The candidates, in input order.
    #[must_use]
    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    /// The `Not imported` rows (at most [`MAX_NOT_IMPORTED`] plus one [`Item::More`]).
    #[must_use]
    pub fn not_imported(&self) -> &[NotImported] {
        &self.not_imported
    }

    pub(crate) fn skip(&mut self, item: Item, why: Why) {
        let row = NotImported { item, why };
        if !self.not_imported.contains(&row) {
            self.not_imported.push(row);
        }
    }

    /// Adds `input` (already checked) unless it equals an earlier candidate or the report holds
    /// [`MAX_PROFILES`] candidates.
    pub(crate) fn push_candidate(&mut self, input: ProfileInput, label: Shown) {
        if self.candidates.iter().any(|c| c.input == input) {
            self.skip(Item::Entry(label), Why::Duplicate);
        } else if self.candidates.len() >= MAX_PROFILES {
            self.skip(Item::Entry(label), Why::OverCap);
        } else {
            self.candidates.push(Candidate { input });
        }
    }

    /// Appends `other`'s candidates (through the duplicate and cap rules) and rows.
    pub(crate) fn merge(&mut self, other: Self) {
        for c in other.candidates {
            let label = Shown::new(&c.input.name);
            self.push_candidate(c.input, label);
        }
        for row in other.not_imported {
            self.skip(row.item, row.why);
        }
    }

    /// Caps the `Not imported` rows at [`MAX_NOT_IMPORTED`], adding one [`Item::More`] row.
    #[must_use]
    pub(crate) fn finish(mut self) -> Self {
        let n = self.not_imported.len();
        if n > MAX_NOT_IMPORTED {
            self.not_imported.truncate(MAX_NOT_IMPORTED);
            self.not_imported.push(NotImported {
                item: Item::More(n - MAX_NOT_IMPORTED),
                why: Why::OverCap,
            });
        }
        self
    }
}

/// The pasted command line, held as a secret (it may contain one). `Debug` is redacted.
pub struct PastedText(SecretString);

impl PastedText {
    /// Wraps `text`.
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self(SecretString::from(text.to_owned()))
    }

    /// The text.
    #[must_use]
    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }
}

impl fmt::Debug for PastedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PastedText(<redacted>)")
    }
}

/// Where a read takes its input (closed list).
pub enum ImportSource {
    /// A file the user chose.
    File(PathBuf),
    /// The two folders of [`CISCO_PROFILE_DIRS`].
    Cisco,
    /// A pasted command line.
    Text(PastedText),
}

impl ImportSource {
    /// A stable tag for log lines: `file`, `cisco` or `paste`.
    #[must_use]
    pub const fn tag(&self) -> &'static str {
        match self {
            Self::File(_) => "file",
            Self::Cisco => "cisco",
            Self::Text(_) => "paste",
        }
    }
}

impl fmt::Debug for ImportSource {
    /// The kind only: a path holds the home folder, a paste may hold a secret.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(_) => f.write_str("File(<path>)"),
            Self::Cisco => f.write_str("Cisco"),
            Self::Text(t) => write!(f, "Text({t:?})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str) -> ProfileInput {
        ProfileInput {
            name: name.into(),
            server_url: format!("{name}.example.com"),
            ..ProfileInput::default()
        }
    }

    #[test]
    fn shown_replaces_controls_and_cuts() {
        assert_eq!(Shown::new("a\0b\u{1b}").as_str(), "a\u{FFFD}b\u{FFFD}");
        assert_eq!(Shown::new(&"é".repeat(100)).as_str().chars().count(), 64);
        assert_eq!(format!("{:?}", Shown::new("SECRETX")), "Shown(7 chars)");
    }

    #[test]
    fn push_candidate_dedupes_and_caps() {
        let mut r = ImportReport::default();
        r.push_candidate(input("a"), Shown::new("a"));
        r.push_candidate(input("a"), Shown::new("a"));
        assert_eq!(r.candidates().len(), 1);
        assert_eq!(r.not_imported()[0].why, Why::Duplicate);
        for i in 0..=MAX_PROFILES {
            r.push_candidate(input(&format!("h{i}")), Shown::new("x"));
        }
        assert_eq!(r.candidates().len(), MAX_PROFILES);
        assert_eq!(r.not_imported().last().unwrap().why, Why::OverCap);
    }

    #[test]
    fn finish_caps_rows() {
        let mut r = ImportReport::default();
        for i in 0..250 {
            r.skip(
                Item::Element(Shown::new(&format!("e{i}"))),
                Why::UnsupportedElement,
            );
        }
        let r = r.finish();
        assert_eq!(r.not_imported().len(), 201);
        assert_eq!(r.not_imported()[200].item, Item::More(50));
        let mut small = ImportReport::default();
        for i in 0..200 {
            small.skip(
                Item::Element(Shown::new(&format!("e{i}"))),
                Why::UnsupportedElement,
            );
        }
        assert_eq!(small.finish().not_imported().len(), 200);
    }

    #[test]
    fn debug_prints_no_value() {
        let src = ImportSource::Text(PastedText::new("PLANTED-SECRET-033"));
        assert_eq!(format!("{src:?}"), "Text(PastedText(<redacted>))");
        let file = ImportSource::File(PathBuf::from("/Users/someone/x.xml"));
        assert_eq!(format!("{file:?}"), "File(<path>)");
        assert_eq!(ImportSource::Cisco.tag(), "cisco");
    }
}
