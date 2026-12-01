//! The root-owned openconnect copy (task 031): its manifest format and the owner / mode / kind
//! rules the Helper's copy check applies to what `fstat` reports. Pure: the Helper's
//! `platform/copy_check.rs` opens and reads, this module decides.
//!
//! The copy (under [`super::paths::COPY_DIR`]) holds exactly `bin/openconnect`,
//! `etc/gnutls-config` (task 031.02), `etc/vpnc-script`, `etc/vpnc-wrapper`, `lib/<name>.dylib`
//! (0 to [`MAX_LIBS`] of them) and [`MANIFEST_NAME`].
//!
//! Manifest format ([`Manifest::parse`], closed): one line per file, `<64 lowercase hex>`, two
//! spaces, the relative path, `\n` (what `shasum -a 256 -c` reads); lines in strictly ascending
//! byte order of the path; the four fixed paths each exactly once; no blank line, no CR; UTF-8;
//! at most [`MAX_MANIFEST_LINES`] lines and [`MAX_MANIFEST`] bytes. A path is one of the closed
//! list [`CopyPath`]: the four fixed paths, or `lib/` + a [`LibName`]. Every other byte string is
//! a [`ManifestError`].

use std::fmt;
use std::time::Duration;

use super::pin::FileKind;

/// How long the Helper waits for one copy check before refusing with `CopyCheckTimeout`.
pub const COPY_CHECK_DEADLINE: Duration = Duration::from_secs(5);
/// At most this many copy checks may be outstanding (a check past its deadline keeps its
/// thread until its read returns); one more is refused without touching the filesystem.
pub const MAX_STALLED_CHECKS: usize = 4;
/// The manifest's size cap in bytes.
pub const MAX_MANIFEST: usize = 64 * 1024;
/// The manifest's line cap: [`MAX_LIBS`] plus the four fixed paths.
pub const MAX_MANIFEST_LINES: usize = 257;
/// The size cap of one copied file in bytes.
pub const MAX_COPY_FILE: u64 = 64 * 1024 * 1024;
/// The longest [`LibName`] in bytes.
pub const MAX_LIB_NAME: usize = 128;
/// The most `lib/` entries a manifest can list: [`MAX_MANIFEST_LINES`] minus the four fixed
/// paths ([`CopyPath::REQUIRED`]).
pub const MAX_LIBS: usize = MAX_MANIFEST_LINES - CopyPath::REQUIRED.len();
/// The manifest's file name in the copy root.
pub const MANIFEST_NAME: &str = "manifest.sha256";
/// The copy root's entries (closed list), sorted.
pub const ROOT_ENTRIES: [&str; 4] = ["bin", "etc", "lib", MANIFEST_NAME];
/// The mode of every directory of the copy the install step creates.
pub const DIR_MODE: u32 = 0o755;
/// The mode of `bin/` and `etc/` files.
pub const EXEC_MODE: u32 = 0o755;
/// The mode of `lib/` files, `etc/gnutls-config` and the manifest.
pub const DATA_MODE: u32 = 0o644;

/// Why a manifest was refused (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ManifestError {
    /// More than [`MAX_MANIFEST`] bytes.
    #[error("manifest too large")]
    TooLarge,
    /// More than [`MAX_MANIFEST_LINES`] lines.
    #[error("manifest has too many lines")]
    TooManyLines,
    /// Not UTF-8.
    #[error("manifest is not UTF-8")]
    NotUtf8,
    /// Holds a carriage return.
    #[error("manifest holds a carriage return")]
    CarriageReturn,
    /// The last byte is not `\n`.
    #[error("manifest has no final newline")]
    NoFinalNewline,
    /// An empty line.
    #[error("manifest has a blank line")]
    BlankLine,
    /// A line without exactly two spaces after its hash.
    #[error("manifest line has no two-space separator")]
    BadSeparator,
    /// A hash that is not 64 lowercase hex digits.
    #[error("manifest hash malformed")]
    BadHash,
    /// A path outside the closed list.
    #[error("manifest path outside the copy layout")]
    BadPath,
    /// A path not after the one before it in byte order.
    #[error("manifest lines not sorted")]
    Unsorted,
    /// A path listed twice.
    #[error("manifest path listed twice")]
    Duplicate,
    /// `bin/openconnect`, `etc/gnutls-config`, `etc/vpnc-script` or `etc/vpnc-wrapper` not listed.
    #[error("manifest misses a required path")]
    MissingRequired,
}

/// A `lib/` file name: `[A-Za-z0-9][A-Za-z0-9._+-]{0,127}` ending `.dylib` (at most
/// [`MAX_LIB_NAME`] bytes). No `/`, so it names one entry of `lib/`; it can't be `.` or `..`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LibName(String);

impl LibName {
    /// Parses a name by the grammar above.
    ///
    /// # Errors
    /// [`ManifestError::BadPath`] for any other string.
    pub fn parse(s: &str) -> Result<Self, ManifestError> {
        let b = s.as_bytes();
        let first_ok = b.first().is_some_and(u8::is_ascii_alphanumeric);
        let rest_ok = b
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'+' | b'-'));
        if first_ok && rest_ok && b.len() <= MAX_LIB_NAME && b.ends_with(b".dylib") {
            Ok(Self(s.to_owned()))
        } else {
            Err(ManifestError::BadPath)
        }
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A path in the copy (closed list).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CopyPath {
    /// `bin/openconnect`.
    Openconnect,
    /// `etc/gnutls-config` (task 031.02): the gnutls system priority file openconnect's
    /// `GNUTLS_SYSTEM_PRIORITY_FILE` names.
    GnutlsConfig,
    /// `etc/vpnc-script`.
    VpncScript,
    /// `etc/vpnc-wrapper` (task 025).
    VpncWrapper,
    /// `lib/<name>`.
    Lib(LibName),
}

impl CopyPath {
    /// The four paths every copy holds, sorted.
    pub const REQUIRED: [Self; 4] = [
        Self::Openconnect,
        Self::GnutlsConfig,
        Self::VpncScript,
        Self::VpncWrapper,
    ];

    /// Parses a relative path by the closed list.
    ///
    /// # Errors
    /// [`ManifestError::BadPath`] for any other string (`..`, an absolute path, `lib/sub/x.dylib`,
    /// a name outside [`LibName`]'s grammar, any other directory).
    pub fn parse(s: &str) -> Result<Self, ManifestError> {
        match s {
            "bin/openconnect" => Ok(Self::Openconnect),
            "etc/gnutls-config" => Ok(Self::GnutlsConfig),
            "etc/vpnc-script" => Ok(Self::VpncScript),
            "etc/vpnc-wrapper" => Ok(Self::VpncWrapper),
            _ => match s.strip_prefix("lib/") {
                Some(name) => LibName::parse(name).map(Self::Lib),
                None => Err(ManifestError::BadPath),
            },
        }
    }

    /// The directory under the copy root: `bin`, `etc` or `lib`.
    #[must_use]
    pub const fn dir(&self) -> &'static str {
        match self {
            Self::Openconnect => "bin",
            Self::GnutlsConfig | Self::VpncScript | Self::VpncWrapper => "etc",
            Self::Lib(_) => "lib",
        }
    }

    /// The file name in [`CopyPath::dir`].
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Openconnect => "openconnect",
            Self::GnutlsConfig => "gnutls-config",
            Self::VpncScript => "vpnc-script",
            Self::VpncWrapper => "vpnc-wrapper",
            Self::Lib(n) => n.as_str(),
        }
    }

    /// `<dir>/<name>`.
    #[must_use]
    pub fn rel(&self) -> String {
        format!("{}/{}", self.dir(), self.name())
    }

    /// The exact mode the file must have: [`EXEC_MODE`] for `bin/openconnect` and the two
    /// `etc/` scripts, [`DATA_MODE`] for `etc/gnutls-config` and `lib/`.
    #[must_use]
    pub const fn mode(&self) -> u32 {
        match self {
            Self::Openconnect | Self::VpncScript | Self::VpncWrapper => EXEC_MODE,
            Self::GnutlsConfig | Self::Lib(_) => DATA_MODE,
        }
    }
}

impl fmt::Display for CopyPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.dir(), self.name())
    }
}

/// One manifest line: a path and the SHA-256 of its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestEntry {
    /// The path.
    pub path: CopyPath,
    /// SHA-256 of the file's bytes.
    pub sha256: [u8; 32],
}

/// A well-formed manifest (the rules in the module docs). Its entries are private, so a value
/// exists only through [`Manifest::parse`] or [`Manifest::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    entries: Vec<ManifestEntry>,
}

const HEX: &[u8; 16] = b"0123456789abcdef";

fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

fn parse_hash(s: &str) -> Result<[u8; 32], ManifestError> {
    let b = s.as_bytes();
    if b.len() != 64 {
        return Err(ManifestError::BadHash);
    }
    let mut out = [0u8; 32];
    for (i, pair) in b.as_chunks::<2>().0.iter().enumerate() {
        let hi = hex_value(pair[0]).ok_or(ManifestError::BadHash)?;
        let lo = hex_value(pair[1]).ok_or(ManifestError::BadHash)?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

fn parse_line(line: &str) -> Result<ManifestEntry, ManifestError> {
    if line.is_empty() {
        return Err(ManifestError::BlankLine);
    }
    let sp = line.find(' ').ok_or(ManifestError::BadSeparator)?;
    let (hash, rest) = line.split_at(sp);
    let path = rest.strip_prefix("  ").ok_or(ManifestError::BadSeparator)?;
    let sha256 = parse_hash(hash)?;
    let path = CopyPath::parse(path)?;
    Ok(ManifestEntry { path, sha256 })
}

impl Manifest {
    /// A manifest of `entries`, sorted by path.
    ///
    /// # Errors
    /// [`ManifestError::Duplicate`], [`ManifestError::MissingRequired`] or
    /// [`ManifestError::TooManyLines`] (more than [`MAX_MANIFEST_LINES`] entries).
    pub fn new(mut entries: Vec<ManifestEntry>) -> Result<Self, ManifestError> {
        entries.sort_by_key(|e| e.path.rel());
        Self::checked(entries)
    }

    fn checked(entries: Vec<ManifestEntry>) -> Result<Self, ManifestError> {
        if entries.len() > MAX_MANIFEST_LINES {
            return Err(ManifestError::TooManyLines);
        }
        for pair in entries.windows(2) {
            match pair[0]
                .path
                .rel()
                .as_bytes()
                .cmp(pair[1].path.rel().as_bytes())
            {
                std::cmp::Ordering::Less => {}
                std::cmp::Ordering::Equal => return Err(ManifestError::Duplicate),
                std::cmp::Ordering::Greater => return Err(ManifestError::Unsorted),
            }
        }
        if !CopyPath::REQUIRED
            .iter()
            .all(|r| entries.iter().any(|e| &e.path == r))
        {
            return Err(ManifestError::MissingRequired);
        }
        Ok(Self { entries })
    }

    /// Parses manifest bytes by the format in the module docs.
    ///
    /// # Errors
    /// The first [`ManifestError`] found, checked in this order: size, UTF-8, CR, empty input
    /// (`MissingRequired`), final newline, line count, each line (blank, separator, hash, path),
    /// order and duplicates, required paths.
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        if bytes.len() > MAX_MANIFEST {
            return Err(ManifestError::TooLarge);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| ManifestError::NotUtf8)?;
        if text.contains('\r') {
            return Err(ManifestError::CarriageReturn);
        }
        if text.is_empty() {
            return Err(ManifestError::MissingRequired);
        }
        let Some(body) = text.strip_suffix('\n') else {
            return Err(ManifestError::NoFinalNewline);
        };
        let lines: Vec<&str> = body.split('\n').collect();
        if lines.len() > MAX_MANIFEST_LINES {
            return Err(ManifestError::TooManyLines);
        }
        let entries = lines
            .into_iter()
            .map(parse_line)
            .collect::<Result<Vec<_>, _>>()?;
        Self::checked(entries)
    }

    /// The manifest text: one `<hex>  <path>\n` line per entry, in order.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::new();
        for e in &self.entries {
            for b in e.sha256 {
                out.push(char::from(HEX[usize::from(b >> 4)]));
                out.push(char::from(HEX[usize::from(b & 0xf)]));
            }
            out.push_str("  ");
            out.push_str(&e.path.rel());
            out.push('\n');
        }
        out
    }

    /// The entries, sorted by path.
    #[must_use]
    pub fn entries(&self) -> &[ManifestEntry] {
        &self.entries
    }

    /// The names the manifest lists in `dir` (`bin`, `etc` or `lib`), in order.
    #[must_use]
    pub fn names_in(&self, dir: &str) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|e| e.path.dir() == dir)
            .map(|e| e.path.name())
            .collect()
    }
}

/// The `fstat` fields (plus the ACL answer) the copy rules read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyMeta {
    /// The kind.
    pub kind: FileKind,
    /// Owner uid.
    pub uid: u32,
    /// Owner gid.
    pub gid: u32,
    /// `st_mode` (the permission bits, `0o7777`, are read).
    pub mode: u32,
    /// Link count.
    pub nlink: u64,
    /// Size in bytes.
    pub size: u64,
    /// `true` unless the extended ACL was read and has no entry.
    pub acl: bool,
}

/// The owner the copy must have: uid 0 and gid 0 in production; the Helper's own euid and egid
/// with `--test-openconnect-dir` (debug builds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expect {
    /// Required owner uid.
    pub uid: u32,
    /// Required owner gid (files and the manifest).
    pub gid: u32,
}

impl Expect {
    /// root:wheel.
    pub const ROOT: Self = Self { uid: 0, gid: 0 };
}

/// Which part of the copy a refusal is about (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyArea {
    /// A directory from the anchor down to the copy root.
    Chain,
    /// `manifest.sha256`.
    Manifest,
    /// `bin/`, `etc/`, `lib/` or a directory listing.
    Dir,
    /// A file the manifest lists.
    File,
}

impl CopyArea {
    /// The log label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chain => "chain",
            Self::Manifest => "manifest",
            Self::Dir => "dir",
            Self::File => "file",
        }
    }
}

macro_rules! copy_reasons {
    ($($area:ident / $v:ident = $label:literal, $doc:literal;)+) => {
        /// Why the copy check refused (closed list). Each reason belongs to one [`CopyArea`].
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[non_exhaustive]
        pub enum CopyReason {
            $(#[doc = $doc] $v,)+
        }

        impl CopyReason {
            /// Every variant.
            pub const ALL: &'static [Self] = &[$(Self::$v,)+];

            /// The `snake_case` log label.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$v => $label,)+ }
            }

            /// The area the reason is about.
            #[must_use]
            pub const fn area(self) -> CopyArea {
                match self { $(Self::$v => CopyArea::$area,)+ }
            }
        }
    };
}

copy_reasons! {
    Chain / ChainOpen = "chain_open", "A directory of the chain could not be opened (missing, a symlink, not a directory).";
    Chain / ChainKind = "chain_kind", "A directory of the chain is not a directory.";
    Chain / ChainOwner = "chain_owner", "A directory of the chain is not owned by the required uid.";
    Chain / ChainWritable = "chain_writable", "A directory of the chain has a group or world write bit.";
    Chain / ChainAcl = "chain_acl", "A directory of the chain carries an ACL entry, or its ACL could not be read.";
    Manifest / ManifestOpen = "manifest_open", "The manifest could not be opened (missing, a symlink).";
    Manifest / ManifestKind = "manifest_kind", "The manifest is not a regular file.";
    Manifest / ManifestOwner = "manifest_owner", "The manifest is not owned by the required uid and gid.";
    Manifest / ManifestMode = "manifest_mode", "The manifest's mode is not exactly 0644.";
    Manifest / ManifestLinks = "manifest_links", "The manifest has more than one link.";
    Manifest / ManifestAcl = "manifest_acl", "The manifest carries an ACL entry, or its ACL could not be read.";
    Manifest / ManifestSize = "manifest_size", "The manifest is larger than its cap.";
    Manifest / ManifestRead = "manifest_read", "The manifest could not be read.";
    Manifest / ManifestMalformed = "manifest_malformed", "The manifest's text fails the format.";
    Dir / DirOpen = "dir_open", "`bin/`, `etc/` or `lib/` could not be opened (missing, a symlink, not a directory).";
    Dir / DirKind = "dir_kind", "`bin/`, `etc/` or `lib/` is not a directory.";
    Dir / DirOwner = "dir_owner", "`bin/`, `etc/` or `lib/` is not owned by the required uid.";
    Dir / DirWritable = "dir_writable", "`bin/`, `etc/` or `lib/` has a group or world write bit.";
    Dir / DirAcl = "dir_acl", "`bin/`, `etc/` or `lib/` carries an ACL entry, or its ACL could not be read.";
    Dir / DirList = "dir_list", "A directory of the copy could not be listed.";
    Dir / Unlisted = "unlisted", "A directory of the copy holds an entry the layout and manifest do not list.";
    File / FileMissing = "file_missing", "A listed file is not there.";
    File / FileSymlink = "file_symlink", "A listed file is a symlink.";
    File / FileOpen = "file_open", "A listed file could not be opened for another reason.";
    File / FileKind = "file_kind", "A listed file is not a regular file.";
    File / FileOwner = "file_owner", "A listed file is not owned by the required uid and gid.";
    File / FileMode = "file_mode", "A listed file's mode is not exactly its required mode.";
    File / FileLinks = "file_links", "A listed file has more than one link.";
    File / FileAcl = "file_acl", "A listed file carries an ACL entry, or its ACL could not be read.";
    File / FileSize = "file_size", "A listed file is larger than its cap.";
    File / FileRead = "file_read", "A listed file could not be read.";
    File / HashMismatch = "hash_mismatch", "A listed file's SHA-256 differs from the manifest.";
}

impl fmt::Display for CopyReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

const WRITE_BY_OTHERS: u32 = 0o022;
const PERM_BITS: u32 = 0o7777;

/// The rule a directory of the chain passes (closed list): a directory, owner uid
/// `expect.uid`, no group or world write bit, no ACL entry.
///
/// # Errors
/// The first failed rule, in that order.
pub fn check_chain_meta(m: &CopyMeta, expect: Expect) -> Result<(), CopyReason> {
    dir_rule(m, expect).map_err(|r| match r {
        DirFail::Kind => CopyReason::ChainKind,
        DirFail::Owner => CopyReason::ChainOwner,
        DirFail::Writable => CopyReason::ChainWritable,
        DirFail::Acl => CopyReason::ChainAcl,
    })
}

/// The rule `bin/`, `etc/` and `lib/` pass: the chain rule, with the `Dir*` reasons.
///
/// # Errors
/// The first failed rule.
pub fn check_dir_meta(m: &CopyMeta, expect: Expect) -> Result<(), CopyReason> {
    dir_rule(m, expect).map_err(|r| match r {
        DirFail::Kind => CopyReason::DirKind,
        DirFail::Owner => CopyReason::DirOwner,
        DirFail::Writable => CopyReason::DirWritable,
        DirFail::Acl => CopyReason::DirAcl,
    })
}

enum DirFail {
    Kind,
    Owner,
    Writable,
    Acl,
}

fn dir_rule(m: &CopyMeta, expect: Expect) -> Result<(), DirFail> {
    match m.kind {
        FileKind::Directory => {}
        _ => return Err(DirFail::Kind),
    }
    if m.uid != expect.uid {
        return Err(DirFail::Owner);
    }
    if m.mode & WRITE_BY_OTHERS != 0 {
        return Err(DirFail::Writable);
    }
    if m.acl {
        return Err(DirFail::Acl);
    }
    Ok(())
}

/// The rule the manifest passes (closed list): a regular file, owner `expect` (uid and gid),
/// mode exactly 0644, one link, no ACL entry, at most [`MAX_MANIFEST`] bytes.
///
/// # Errors
/// The first failed rule, in that order.
pub fn check_manifest_meta(m: &CopyMeta, expect: Expect) -> Result<(), CopyReason> {
    match m.kind {
        FileKind::Regular => {}
        _ => return Err(CopyReason::ManifestKind),
    }
    if m.uid != expect.uid || m.gid != expect.gid {
        return Err(CopyReason::ManifestOwner);
    }
    if m.mode & PERM_BITS != DATA_MODE {
        return Err(CopyReason::ManifestMode);
    }
    if m.nlink != 1 {
        return Err(CopyReason::ManifestLinks);
    }
    if m.acl {
        return Err(CopyReason::ManifestAcl);
    }
    if m.size > MAX_MANIFEST as u64 {
        return Err(CopyReason::ManifestSize);
    }
    Ok(())
}

/// The rule a listed file passes (closed list): a regular file, owner `expect` (uid and gid),
/// mode exactly `path.mode()`, one link, no ACL entry, at most [`MAX_COPY_FILE`] bytes.
///
/// # Errors
/// The first failed rule, in that order.
pub fn check_file_meta(m: &CopyMeta, path: &CopyPath, expect: Expect) -> Result<(), CopyReason> {
    match m.kind {
        FileKind::Regular => {}
        FileKind::Symlink => return Err(CopyReason::FileSymlink),
        _ => return Err(CopyReason::FileKind),
    }
    if m.uid != expect.uid || m.gid != expect.gid {
        return Err(CopyReason::FileOwner);
    }
    if m.mode & PERM_BITS != path.mode() {
        return Err(CopyReason::FileMode);
    }
    if m.nlink != 1 {
        return Err(CopyReason::FileLinks);
    }
    if m.acl {
        return Err(CopyReason::FileAcl);
    }
    if m.size > MAX_COPY_FILE {
        return Err(CopyReason::FileSize);
    }
    Ok(())
}

/// Whether a directory listing holds only `allowed` names (`.` and `..` are not entries).
///
/// # Errors
/// [`CopyReason::Unlisted`] for the first other name.
pub fn check_listing<S: AsRef<[u8]>>(names: &[S], allowed: &[&str]) -> Result<(), CopyReason> {
    for n in names {
        let n = n.as_ref();
        if n == b"." || n == b".." {
            continue;
        }
        if !allowed.iter().any(|a| a.as_bytes() == n) {
            return Err(CopyReason::Unlisted);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;
