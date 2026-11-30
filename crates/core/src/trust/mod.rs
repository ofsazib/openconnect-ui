//! The Trusted network rule (task 023): the Wi-Fi names (SSIDs) on which the app never connects
//! on its own and, if the user wants, disconnects when it joins one. Not the Server fingerprint
//! trust flow ([`crate::trust_model`]). Pure: no OS call, no clock of its own.
//!
//! - [`Ssid`]: 1..=[`MAX_SSID_BYTES`] bytes of UTF-8 with no Unicode control character (Cc),
//!   built only by [`Ssid::parse`]. Its text is private to this module: it leaves only through
//!   [`status_text`] (the menu line), [`row_text`] (a Settings row) and [`toml_string`] (the
//!   escaped `settings.toml` value), each `pub(crate)`. It has no `Display`; its `Debug` prints
//!   `Ssid(<redacted>)`. A Wi-Fi name is personal data: it is never logged.
//! - [`TrustedList`]: at most [`MAX_TRUSTED`] names, unique by exact bytes (case-sensitive, no
//!   Unicode normalization).
//! - [`LocationAuth`]: the Location authorization, from the raw `CLAuthorizationStatus`
//!   ([`LocationAuth::from_raw`]; a value outside 0..=4 is `Unknown`, never authorized).
//! - [`on_trusted`]: authorized, a current name, and that name listed.
//! - The ports the Agent implements: [`WifiInfo`] (a blocking read, on a worker only) and
//!   [`LocationAccess`] (main thread).
//! - [`TrustWatch`]: what the Agent's Reconnect policy driver keeps between readings; its rules
//!   are the closed table on the type.

#[cfg(test)]
mod tests;

use std::fmt;
use std::time::{Duration, Instant};

use crate::netwatch::DEBOUNCE;
use crate::settings::AppSettings;

/// The longest SSID, in bytes (IEEE 802.11).
pub const MAX_SSID_BYTES: usize = 32;
/// The most trusted networks.
pub const MAX_TRUSTED: usize = 50;
/// After a wake, how long a "no Wi-Fi name" reading or a lost network keeps the verdict.
pub const WAKE_GRACE: Duration = Duration::from_secs(10);

/// Why a name or a list was refused (closed list). Holds no name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SsidError {
    /// The name is empty.
    #[error("empty")]
    Empty,
    /// The name is longer than 32 bytes.
    #[error("longer than 32 bytes")]
    TooLong,
    /// The name holds a control character.
    #[error("control character")]
    ControlChar,
    /// The name is already listed.
    #[error("duplicate")]
    Duplicate,
    /// The list would hold more than 50 names.
    #[error("more than 50 names")]
    TooMany,
}

impl SsidError {
    /// The Settings window's field error.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Empty => "Enter a network name",
            Self::TooLong => "A network name is at most 32 bytes",
            Self::ControlChar => "A network name can't contain control characters",
            Self::Duplicate => "This network is already in the list",
            Self::TooMany => "At most 50 trusted networks",
        }
    }
}

/// A Wi-Fi network name (see the module docs). Its text can't be read outside this module:
///
/// ```compile_fail
/// let ssid = ocui_core::trust::Ssid::parse("Home").unwrap();
/// let _text: &str = ssid.as_str();
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct Ssid(String);

impl Ssid {
    /// The name `text`, when it is 1..=32 bytes with no control character.
    ///
    /// # Errors
    ///
    /// `Empty`, `TooLong` or `ControlChar`.
    pub fn parse(text: &str) -> Result<Self, SsidError> {
        if text.is_empty() {
            return Err(SsidError::Empty);
        }
        if text.len() > MAX_SSID_BYTES {
            return Err(SsidError::TooLong);
        }
        if text.chars().any(char::is_control) {
            return Err(SsidError::ControlChar);
        }
        Ok(Self(text.to_owned()))
    }

    /// The text; private to this module (module docs).
    fn as_str(&self) -> &str {
        &self.0
    }
}

/// Prints no name.
impl fmt::Debug for Ssid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Ssid(<redacted>)")
    }
}

/// The menu status line while the policy is held: `On trusted network — <ssid>`.
#[must_use]
pub(crate) fn status_text(ssid: &Ssid) -> String {
    format!("On trusted network — {}", ssid.as_str())
}

/// A Settings row's text: the name.
#[must_use]
pub(crate) fn row_text(ssid: &Ssid) -> String {
    ssid.as_str().to_owned()
}

/// The name as a TOML string value, escaped by toml.
#[must_use]
pub(crate) fn toml_string(ssid: &Ssid) -> String {
    toml::Value::String(ssid.as_str().to_owned()).to_string()
}

/// The trusted networks (see the module docs). `Default`: empty.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct TrustedList(Vec<Ssid>);

/// Prints the count only.
impl fmt::Debug for TrustedList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TrustedList({} networks)", self.0.len())
    }
}

impl TrustedList {
    /// The list of `names`.
    ///
    /// # Errors
    ///
    /// `TooMany` past 50 names; `Duplicate` for a name listed twice.
    pub fn new(names: Vec<Ssid>) -> Result<Self, SsidError> {
        if names.len() > MAX_TRUSTED {
            return Err(SsidError::TooMany);
        }
        for (i, n) in names.iter().enumerate() {
            if names[..i].contains(n) {
                return Err(SsidError::Duplicate);
            }
        }
        Ok(Self(names))
    }

    /// The list with `ssid` added at the end.
    ///
    /// # Errors
    ///
    /// `Duplicate` when it is listed; `TooMany` when 50 are listed.
    pub fn with(&self, ssid: Ssid) -> Result<Self, SsidError> {
        if self.contains(&ssid) {
            return Err(SsidError::Duplicate);
        }
        if self.0.len() >= MAX_TRUSTED {
            return Err(SsidError::TooMany);
        }
        let mut names = self.0.clone();
        names.push(ssid);
        Ok(Self(names))
    }

    /// The list without `ssid` (unchanged when it isn't listed).
    #[must_use]
    pub fn without(&self, ssid: &Ssid) -> Self {
        Self(self.0.iter().filter(|s| *s != ssid).cloned().collect())
    }

    /// Whether `ssid` is listed (exact bytes).
    #[must_use]
    pub fn contains(&self, ssid: &Ssid) -> bool {
        self.0.contains(ssid)
    }

    /// The names in order.
    pub fn iter(&self) -> impl Iterator<Item = &Ssid> {
        self.0.iter()
    }

    /// How many names are listed.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// No name is listed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The Location authorization (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocationAuth {
    /// The user was not asked yet.
    NotDetermined,
    /// Location is restricted (parental controls, a profile).
    Restricted,
    /// The user denied (or revoked) it.
    Denied,
    /// Always or when in use.
    Authorized,
    /// A value this build doesn't know: not authorized.
    Unknown,
}

impl LocationAuth {
    /// The authorization of a raw `CLAuthorizationStatus`: 0 `NotDetermined`, 1 `Restricted`,
    /// 2 `Denied`, 3 (`AuthorizedAlways`) and 4 (`AuthorizedWhenInUse`) `Authorized`; every
    /// other value `Unknown`.
    #[must_use]
    pub const fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::NotDetermined,
            1 => Self::Restricted,
            2 => Self::Denied,
            3 | 4 => Self::Authorized,
            _ => Self::Unknown,
        }
    }

    /// Only `Authorized`.
    #[must_use]
    pub const fn is_authorized(self) -> bool {
        matches!(self, Self::Authorized)
    }

    /// The Settings note shows: `Denied`, `Restricted`, `Unknown`.
    #[must_use]
    pub const fn needs_note(self) -> bool {
        matches!(self, Self::Denied | Self::Restricted | Self::Unknown)
    }

    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::NotDetermined => "not_determined",
            Self::Restricted => "restricted",
            Self::Denied => "denied",
            Self::Authorized => "authorized",
            Self::Unknown => "unknown",
        }
    }
}

/// What a read learned of the Wi-Fi name (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SsidRead {
    /// The name was read (authorized, asked for, and the call returned); `None`: no Wi-Fi name
    /// (Wi-Fi off, Ethernet only, or a name [`Ssid::parse`] refuses).
    Read(Option<Ssid>),
    /// No name was read: not authorized, or not asked for (the list is empty).
    NotRead,
}

/// One reading of the Wi-Fi side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiReading {
    /// The Location authorization.
    pub auth: LocationAuth,
    /// The name.
    pub ssid: SsidRead,
}

/// The Wi-Fi port: a blocking read, called on a worker only.
pub trait WifiInfo: Send + Sync {
    /// The authorization, and the name when `want_ssid` and authorized (no prompt).
    fn read(&self, want_ssid: bool) -> WifiReading;
}

/// The Location port (main thread).
pub trait LocationAccess {
    /// Asks for Location authorization (`requestWhenInUseAuthorization`).
    fn request(&self);
    /// Opens Privacy & Security → Location Services; `false` when it could not.
    fn open_settings(&self) -> bool;
}

/// Whether the current network is trusted: `authorized`, a current name, and that name listed.
#[must_use]
pub fn on_trusted(current_ssid: Option<&Ssid>, settings: &AppSettings, authorized: bool) -> bool {
    authorized && current_ssid.is_some_and(|s| settings.trusted().contains(s))
}

/// What the driver reports after a reading (see [`TrustWatch`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustReport {
    /// The trusted network the Mac is on, if any.
    pub trusted: Option<Ssid>,
    /// The Location authorization.
    pub auth: LocationAuth,
    /// A trusted network was joined with `disconnect_on_trusted` on: end the Tunnel.
    pub disconnect: bool,
}

impl TrustReport {
    /// On a trusted network.
    #[must_use]
    pub const fn on(&self) -> bool {
        self.trusted.is_some()
    }
}

/// The join baseline: the name of the last successful `Read`, or none.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Baseline {
    /// No successful read since start, or since the last `NotRead` / empty list.
    Unset,
    /// The last successful read's name (`None`: no Wi-Fi name).
    Read(Option<Ssid>),
}

/// The trust state between readings. "trusted(x)" = [`on_trusted`] of `x` with the last
/// authorization; the baseline is the name of the last successful `Read` (none: no baseline).
/// Rules (closed, first matching row):
///
/// | input | verdict | baseline | report |
/// | --- | --- | --- | --- |
/// | `on_reading{Read(None)}` at `now <` the wake grace's end | kept | kept | none |
/// | `on_reading{auth, Read(x)}` | `(trusted(x) ? x : None, auth)` | `Some(x)` | `disconnect` = trusted(x) ∧ baseline before `Some(prev)` ∧ `prev ≠ x` ∧ flag |
/// | `on_reading{auth, NotRead}` | `(None, auth)` | none | never `disconnect` |
/// | `on_read_failed`, no verdict yet | `(None, last auth)` | none | always |
/// | `on_read_failed`, a verdict | kept | kept | none |
/// | `on_lost` before the wake grace's end | kept | kept | none |
/// | `on_lost`, last auth `Authorized`, list non-empty | as `Read(None)` | `Some(None)` | never `disconnect` |
/// | `on_lost` otherwise | as `NotRead` | none | — |
/// | `on_settings` | recomputed from the baseline | kept; none when the list is empty | never `disconnect`; a read is due when the list went from empty to non-empty |
/// | `on_wake(now)` | — | — | none; grace until `now + WAKE_GRACE`; opens the window |
/// | `on_changed(now)` | — | — | none; opens the window until `now + DEBOUNCE` when none is open |
///
/// A report is made for the first verdict, then when the verdict changed or `disconnect` is set.
/// [`TrustWatch::poll`] says a read is due when the window closes and at the grace's end.
#[derive(Debug, Clone)]
pub struct TrustWatch {
    list: TrustedList,
    flag: bool,
    verdict: Option<(Option<Ssid>, LocationAuth)>,
    baseline: Baseline,
    last_auth: LocationAuth,
    window: Option<Instant>,
    grace: Option<Instant>,
}

impl TrustWatch {
    /// A watch over `settings`' list and flag, with no reading yet.
    #[must_use]
    pub fn new(settings: &AppSettings) -> Self {
        Self {
            list: settings.trusted().clone(),
            flag: settings.disconnect_on_trusted(),
            verdict: None,
            baseline: Baseline::Unset,
            last_auth: LocationAuth::NotDetermined,
            window: None,
            grace: None,
        }
    }

    /// Whether a read should ask for the name: the list is non-empty.
    #[must_use]
    pub fn want_ssid(&self) -> bool {
        !self.list.is_empty()
    }

    fn trusted(&self, ssid: Option<&Ssid>, auth: LocationAuth) -> Option<Ssid> {
        (auth.is_authorized() && ssid.is_some_and(|s| self.list.contains(s)))
            .then(|| ssid.cloned())
            .flatten()
    }

    fn report(
        &mut self,
        trusted: Option<Ssid>,
        auth: LocationAuth,
        disconnect: bool,
    ) -> Option<TrustReport> {
        let verdict = (trusted.clone(), auth);
        let changed = self.verdict.as_ref() != Some(&verdict);
        self.verdict = Some(verdict);
        (changed || disconnect).then_some(TrustReport {
            trusted,
            auth,
            disconnect,
        })
    }

    fn in_grace(&self, now: Instant) -> bool {
        self.grace.is_some_and(|until| now < until)
    }

    fn read_none(&mut self, auth: LocationAuth) -> Option<TrustReport> {
        self.last_auth = auth;
        self.baseline = Baseline::Read(None);
        self.report(None, auth, false)
    }

    fn not_read(&mut self, auth: LocationAuth) -> Option<TrustReport> {
        self.last_auth = auth;
        self.baseline = Baseline::Unset;
        self.report(None, auth, false)
    }

    /// A reading at `now` (table row 1–3).
    pub fn on_reading(&mut self, reading: WifiReading, now: Instant) -> Option<TrustReport> {
        match reading.ssid {
            SsidRead::Read(None) if self.in_grace(now) => {
                tracing::debug!(event = "wifi_read_ignored", reason = "wake_grace");
                None
            }
            SsidRead::Read(x) => {
                let auth = reading.auth;
                self.last_auth = auth;
                let trusted = self.trusted(x.as_ref(), auth);
                let joined = trusted.is_some()
                    && matches!(&self.baseline, Baseline::Read(prev) if *prev != x);
                self.baseline = Baseline::Read(x);
                self.report(trusted, auth, joined && self.flag)
            }
            SsidRead::NotRead => self.not_read(reading.auth),
        }
    }

    /// A read failed (timeout, failed task, one in flight).
    pub fn on_read_failed(&mut self) -> Option<TrustReport> {
        if self.verdict.is_some() {
            return None;
        }
        self.baseline = Baseline::Unset;
        self.report(None, self.last_auth, false)
    }

    /// The network was lost at `now`: no Wi-Fi name, without an OS call.
    pub fn on_lost(&mut self, now: Instant) -> Option<TrustReport> {
        if self.in_grace(now) {
            return None;
        }
        if self.last_auth.is_authorized() && !self.list.is_empty() {
            self.read_none(self.last_auth)
        } else {
            self.not_read(self.last_auth)
        }
    }

    /// The settings changed: the report (when the verdict changed) and whether a read is due.
    pub fn on_settings(&mut self, settings: &AppSettings) -> (Option<TrustReport>, bool) {
        let was_empty = self.list.is_empty();
        self.list = settings.trusted().clone();
        self.flag = settings.disconnect_on_trusted();
        if self.list.is_empty() {
            self.baseline = Baseline::Unset;
        }
        let read_now = was_empty && !self.list.is_empty();
        if self.verdict.is_none() {
            return (None, read_now);
        }
        let base = match &self.baseline {
            Baseline::Read(name) => name.clone(),
            Baseline::Unset => None,
        };
        let trusted = self.trusted(base.as_ref(), self.last_auth);
        (self.report(trusted, self.last_auth, false), read_now)
    }

    /// A Wi-Fi name or authorization change event at `now`.
    pub fn on_changed(&mut self, now: Instant) {
        if self.window.is_none() {
            self.window = Some(now + DEBOUNCE);
        }
    }

    /// The Mac woke at `now`.
    pub fn on_wake(&mut self, now: Instant) {
        self.grace = Some(now + WAKE_GRACE);
        self.on_changed(now);
    }

    /// When [`TrustWatch::poll`] must run.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match (self.window, self.grace) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, None) => a,
            (None, b) => b,
        }
    }

    /// Time passed: `true` when a read is due (the window closed, or the grace ended).
    pub fn poll(&mut self, now: Instant) -> bool {
        let mut due = false;
        if self.window.is_some_and(|w| now >= w) {
            self.window = None;
            due = true;
        }
        if self.grace.is_some_and(|g| now >= g) {
            self.grace = None;
            due = true;
        }
        due
    }
}
