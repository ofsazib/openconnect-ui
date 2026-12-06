//! The login-item port (task 021): Open at login through macOS `SMAppService.mainApp`.
//!
//! [`LoginItem`] is the port the Agent's `platform/` implements (tests fake it). This module holds
//! the OS-neutral parts: the closed list of statuses ([`LoginItemStatus::from_raw`]: raw values
//! 0..=3, anything else is [`UnknownStatus`]), the closed list of errors
//! ([`LoginItemError::from_code`]: codes 3, 6, 11 and 12 by name, anything else
//! [`LoginItemError::Other`]), the closed list of app locations ([`AppLocation::classify`]), and
//! the worker's rules ([`run`]): every register or unregister call is followed by a status read
//! and a location read, so the caller always gets the status macOS reports.

use std::fmt;
use std::path::{Component, Path};
use std::sync::atomic::{AtomicU64, Ordering};

/// The status of the app's login item (closed list: `SMAppService.Status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginItemStatus {
    /// Registered and allowed to run at login (`enabled`, raw 1).
    Enabled,
    /// Not registered (`notRegistered`, raw 0).
    NotRegistered,
    /// Registered, waiting for the user's approval in System Settings (`requiresApproval`, raw 2).
    RequiresApproval,
    /// macOS can't find the app's service (`notFound`, raw 3): an unbundled dev run, or an
    /// installed app never registered (seen on v0.1.3 in /Applications).
    NotFound,
}

/// A raw status value outside 0..=3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownStatus(pub isize);

impl LoginItemStatus {
    /// The status of a raw `SMAppServiceStatus` value: 0 → `NotRegistered`, 1 → `Enabled`,
    /// 2 → `RequiresApproval`, 3 → `NotFound`.
    ///
    /// # Errors
    /// Every other value, as [`UnknownStatus`].
    pub const fn from_raw(raw: isize) -> Result<Self, UnknownStatus> {
        match raw {
            0 => Ok(Self::NotRegistered),
            1 => Ok(Self::Enabled),
            2 => Ok(Self::RequiresApproval),
            3 => Ok(Self::NotFound),
            other => Err(UnknownStatus(other)),
        }
    }

    /// Whether the checkbox shows checked: `Enabled` and `RequiresApproval`.
    #[must_use]
    pub const fn is_on(self) -> bool {
        match self {
            Self::Enabled | Self::RequiresApproval => true,
            Self::NotRegistered | Self::NotFound => false,
        }
    }

    /// The log tag (closed list).
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::NotRegistered => "not_registered",
            Self::RequiresApproval => "requires_approval",
            Self::NotFound => "not_found",
        }
    }
}

/// Where the running app sits (closed list), from its executable's path
/// ([`AppLocation::classify`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppLocation {
    /// `<X>.app/Contents/MacOS/<exe>` with the bundle directly in `/Applications` or
    /// `$HOME/Applications`.
    Applications,
    /// A bundle anywhere else (Downloads, a translocated copy, a sub-folder of /Applications), or a
    /// path that is relative, holds a `..` component, or could not be read.
    Elsewhere,
    /// Not run from an `.app` bundle (an unbundled dev run).
    NotBundled,
}

impl AppLocation {
    /// The location of the executable at `exe`, with `home` the user's home directory:
    /// 1. `exe` relative, or any component after the root other than a plain name (a `..`;
    ///    `Path::components` drops an inner `.`) → `Elsewhere`;
    /// 2. `exe`'s parent not named `MacOS`, its parent not named `Contents`, or the next parent's
    ///    extension not exactly `app` (case-sensitive) → `NotBundled`;
    /// 3. the bundle's parent equal to `/Applications`, or to `home` + `Applications` when `home`
    ///    is given (whole-path equality) → `Applications`; any other parent → `Elsewhere`.
    #[must_use]
    pub fn classify(exe: &Path, home: Option<&Path>) -> Self {
        let mut components = exe.components();
        if components.next() != Some(Component::RootDir)
            || !components.all(|c| matches!(c, Component::Normal(_)))
        {
            return Self::Elsewhere;
        }
        let named =
            |p: Option<&Path>, name: &str| p.and_then(Path::file_name).is_some_and(|n| n == name);
        let macos = exe.parent();
        let contents = macos.and_then(Path::parent);
        let bundle = contents.and_then(Path::parent);
        let is_app = bundle.and_then(Path::extension).is_some_and(|e| e == "app");
        if !named(macos, "MacOS") || !named(contents, "Contents") || !is_app {
            return Self::NotBundled;
        }
        let Some(dir) = bundle.and_then(Path::parent) else {
            return Self::NotBundled;
        };
        let in_home = home.is_some_and(|h| dir == h.join("Applications"));
        if dir == Path::new("/Applications") || in_home {
            Self::Applications
        } else {
            Self::Elsewhere
        }
    }

    /// The log tag (closed list).
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Applications => "applications",
            Self::Elsewhere => "elsewhere",
            Self::NotBundled => "not_bundled",
        }
    }
}

/// A failed register or unregister call (closed list over the `SMErrors` codes it names).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginItemError {
    /// `kSMErrorAlreadyRegistered` (12).
    AlreadyRegistered,
    /// `kSMErrorJobNotFound` (6).
    JobNotFound,
    /// `kSMErrorLaunchDeniedByUser` (11).
    LaunchDeniedByUser,
    /// `kSMErrorInvalidSignature` (3).
    InvalidSignature,
    /// Any other code.
    Other(isize),
}

impl LoginItemError {
    /// The error of an `NSError` code: 12, 6, 11 and 3 by name; every other code `Other(code)`.
    /// The error domain is not checked (task doc Known limit 4).
    #[must_use]
    pub const fn from_code(code: isize) -> Self {
        match code {
            12 => Self::AlreadyRegistered,
            6 => Self::JobNotFound,
            11 => Self::LaunchDeniedByUser,
            3 => Self::InvalidSignature,
            other => Self::Other(other),
        }
    }

    /// The code it stands for.
    #[must_use]
    pub const fn code(self) -> isize {
        match self {
            Self::AlreadyRegistered => 12,
            Self::JobNotFound => 6,
            Self::LaunchDeniedByUser => 11,
            Self::InvalidSignature => 3,
            Self::Other(code) => code,
        }
    }
}

/// The app's login item as the OS manages it. Each call may block (an XPC call): callers run
/// it on a worker thread.
pub trait LoginItem: Send + Sync {
    /// The raw `SMAppServiceStatus`.
    fn status(&self) -> isize;
    /// Registers the app to open at login.
    ///
    /// # Errors
    /// The OS's error.
    fn register(&self) -> Result<(), LoginItemError>;
    /// Unregisters it.
    ///
    /// # Errors
    /// The OS's error.
    fn unregister(&self) -> Result<(), LoginItemError>;
    /// Opens System Settings > Login Items.
    fn open_login_items(&self);
    /// Where the running app sits.
    fn location(&self) -> AppLocation;
}

/// A login-item job (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginItemJob {
    /// Read the status.
    Read,
    /// Register, then read the status.
    Register,
    /// Unregister, then read the status.
    Unregister,
    /// Open System Settings > Login Items (no result).
    OpenLoginItems,
}

impl LoginItemJob {
    /// The log tag (closed list).
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Register => "register",
            Self::Unregister => "unregister",
            Self::OpenLoginItems => "open_login_items",
        }
    }
}

/// The Settings window that sent a request: each window takes a new one, so a window can tell
/// its own results from those of a window closed earlier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowEpoch(u64);

static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);

impl WindowEpoch {
    /// An epoch no earlier call returned in this process.
    #[must_use]
    pub fn next() -> Self {
        Self(NEXT_EPOCH.fetch_add(1, Ordering::Relaxed))
    }
}

/// A job and the window that sent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginItemRequest {
    /// The window.
    pub epoch: WindowEpoch,
    /// The job.
    pub job: LoginItemJob,
}

/// What a job did.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LoginItemResult {
    /// The window that sent it.
    pub epoch: WindowEpoch,
    /// The job.
    pub job: LoginItemJob,
    /// The register / unregister call's result (`Ok` for `Read`).
    pub call: Result<(), LoginItemError>,
    /// The status read after the call.
    pub status: Result<LoginItemStatus, UnknownStatus>,
    /// The app's location, read after the status.
    pub location: AppLocation,
}

impl fmt::Debug for LoginItemResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginItemResult")
            .field("job", &self.job)
            .field("call", &self.call)
            .field("status", &self.status)
            .field("location", &self.location.tag())
            .finish_non_exhaustive()
    }
}

/// Runs `req` against `item`: `Read` reads the status; `Register` registers (an
/// `AlreadyRegistered` error counts as done), then reads; `Unregister` unregisters (a
/// `JobNotFound` error counts as done), then reads; `OpenLoginItems` opens System Settings and
/// returns `None`. After the status it reads the location.
pub fn run(item: &dyn LoginItem, req: LoginItemRequest) -> Option<LoginItemResult> {
    let call = match req.job {
        LoginItemJob::Read => Ok(()),
        LoginItemJob::Register => match item.register() {
            Err(LoginItemError::AlreadyRegistered) => Ok(()),
            other => other,
        },
        LoginItemJob::Unregister => match item.unregister() {
            Err(LoginItemError::JobNotFound) => Ok(()),
            other => other,
        },
        LoginItemJob::OpenLoginItems => {
            item.open_login_items();
            return None;
        }
    };
    let status = LoginItemStatus::from_raw(item.status());
    Some(LoginItemResult {
        epoch: req.epoch,
        job: req.job,
        call,
        status,
        location: item.location(),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// A fake: a raw status, the next register / unregister results, and a call log.
    struct Fake {
        raw: isize,
        register: Result<(), LoginItemError>,
        unregister: Result<(), LoginItemError>,
        calls: Mutex<Vec<&'static str>>,
    }

    impl Fake {
        fn new(raw: isize) -> Self {
            Self {
                raw,
                register: Ok(()),
                unregister: Ok(()),
                calls: Mutex::new(Vec::new()),
            }
        }
        fn calls(&self) -> Vec<&'static str> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl LoginItem for Fake {
        fn status(&self) -> isize {
            self.calls.lock().unwrap().push("status");
            self.raw
        }
        fn register(&self) -> Result<(), LoginItemError> {
            self.calls.lock().unwrap().push("register");
            self.register
        }
        fn unregister(&self) -> Result<(), LoginItemError> {
            self.calls.lock().unwrap().push("unregister");
            self.unregister
        }
        fn open_login_items(&self) {
            self.calls.lock().unwrap().push("open");
        }
        fn location(&self) -> AppLocation {
            self.calls.lock().unwrap().push("location");
            AppLocation::Elsewhere
        }
    }

    /// T1: raw 0..=3 map to the four statuses; every other value is refused.
    #[test]
    fn from_raw_closed_list() {
        assert_eq!(
            LoginItemStatus::from_raw(0),
            Ok(LoginItemStatus::NotRegistered)
        );
        assert_eq!(LoginItemStatus::from_raw(1), Ok(LoginItemStatus::Enabled));
        assert_eq!(
            LoginItemStatus::from_raw(2),
            Ok(LoginItemStatus::RequiresApproval)
        );
        assert_eq!(LoginItemStatus::from_raw(3), Ok(LoginItemStatus::NotFound));
        for raw in [-1, 4, 5, isize::MAX, isize::MIN] {
            assert_eq!(
                LoginItemStatus::from_raw(raw),
                Err(UnknownStatus(raw)),
                "{raw}"
            );
        }
    }

    /// `is_on`: `Enabled` and `RequiresApproval` only.
    #[test]
    fn is_on_table() {
        assert!(LoginItemStatus::Enabled.is_on());
        assert!(LoginItemStatus::RequiresApproval.is_on());
        assert!(!LoginItemStatus::NotRegistered.is_on());
        assert!(!LoginItemStatus::NotFound.is_on());
    }

    /// T2: codes 3, 6, 11, 12 by name; every other code is `Other`, and `code` round-trips.
    #[test]
    fn from_code_closed_list() {
        assert_eq!(
            LoginItemError::from_code(12),
            LoginItemError::AlreadyRegistered
        );
        assert_eq!(LoginItemError::from_code(6), LoginItemError::JobNotFound);
        assert_eq!(
            LoginItemError::from_code(11),
            LoginItemError::LaunchDeniedByUser
        );
        assert_eq!(
            LoginItemError::from_code(3),
            LoginItemError::InvalidSignature
        );
        for code in [0, 2, 4, 13, -1, isize::MAX] {
            assert_eq!(
                LoginItemError::from_code(code),
                LoginItemError::Other(code),
                "{code}"
            );
        }
        for code in [3, 6, 11, 12, 0, 2, 13, -1] {
            assert_eq!(LoginItemError::from_code(code).code(), code);
        }
    }

    /// T3: the worker's rules over (job × fake result), with the exact call order.
    #[test]
    fn run_table() {
        use LoginItemError as E;
        use LoginItemJob as J;
        type Row = (
            J,
            Result<(), E>,
            Result<(), E>,
            Option<Result<(), E>>,
            &'static [&'static str],
        );
        let rows: [Row; 10] = [
            (
                J::Read,
                Ok(()),
                Ok(()),
                Some(Ok(())),
                &["status", "location"],
            ),
            (
                J::Register,
                Ok(()),
                Ok(()),
                Some(Ok(())),
                &["register", "status", "location"],
            ),
            (
                J::Register,
                Err(E::AlreadyRegistered),
                Ok(()),
                Some(Ok(())),
                &["register", "status", "location"],
            ),
            (
                J::Register,
                Err(E::JobNotFound),
                Ok(()),
                Some(Err(E::JobNotFound)),
                &["register", "status", "location"],
            ),
            (
                J::Register,
                Err(E::Other(5)),
                Ok(()),
                Some(Err(E::Other(5))),
                &["register", "status", "location"],
            ),
            (
                J::Unregister,
                Ok(()),
                Ok(()),
                Some(Ok(())),
                &["unregister", "status", "location"],
            ),
            (
                J::Unregister,
                Ok(()),
                Err(E::JobNotFound),
                Some(Ok(())),
                &["unregister", "status", "location"],
            ),
            (
                J::Unregister,
                Ok(()),
                Err(E::AlreadyRegistered),
                Some(Err(E::AlreadyRegistered)),
                &["unregister", "status", "location"],
            ),
            (
                J::Unregister,
                Ok(()),
                Err(E::LaunchDeniedByUser),
                Some(Err(E::LaunchDeniedByUser)),
                &["unregister", "status", "location"],
            ),
            (J::OpenLoginItems, Ok(()), Ok(()), None, &["open"]),
        ];
        for (job, register, unregister, want, calls) in rows {
            let mut fake = Fake::new(1);
            fake.register = register;
            fake.unregister = unregister;
            let epoch = WindowEpoch::next();
            let got = run(&fake, LoginItemRequest { epoch, job });
            assert_eq!(
                got.map(|r| r.call),
                want,
                "{job:?} {register:?} {unregister:?}"
            );
            if let Some(r) = got {
                assert_eq!(r.epoch, epoch);
                assert_eq!(r.job, job);
                assert_eq!(r.status, Ok(LoginItemStatus::Enabled));
                assert_eq!(r.location, AppLocation::Elsewhere);
            }
            assert_eq!(fake.calls(), calls, "{job:?}");
        }
    }

    /// The read-back carries an unknown raw value as `Err`.
    #[test]
    fn run_reports_unknown_status() {
        let fake = Fake::new(9);
        let r = run(
            &fake,
            LoginItemRequest {
                epoch: WindowEpoch::next(),
                job: LoginItemJob::Read,
            },
        )
        .unwrap();
        assert_eq!(r.status, Err(UnknownStatus(9)));
    }

    /// Task 021.01: the location table over bundle shapes and parents (exact whole-path match).
    #[test]
    fn classify_table() {
        use AppLocation as L;
        let home = Some(Path::new("/Users/u"));
        let rows: [(&str, Option<&Path>, L); 16] = [
            (
                "/Applications/OpenConnect UI.app/Contents/MacOS/agent",
                home,
                L::Applications,
            ),
            (
                "/Applications/OpenConnect UI.app/Contents/MacOS/agent",
                None,
                L::Applications,
            ),
            (
                "/Users/u/Applications/X.app/Contents/MacOS/agent",
                home,
                L::Applications,
            ),
            (
                "/Users/u/Applications/X.app/Contents/MacOS/agent",
                None,
                L::Elsewhere,
            ),
            (
                "/Users/v/Applications/X.app/Contents/MacOS/agent",
                home,
                L::Elsewhere,
            ),
            (
                "/Users/u/Downloads/X.app/Contents/MacOS/agent",
                home,
                L::Elsewhere,
            ),
            (
                "/private/var/folders/ab/T/AppTranslocation/0A1B/d/X.app/Contents/MacOS/agent",
                home,
                L::Elsewhere,
            ),
            (
                "/Applications/Sub/X.app/Contents/MacOS/agent",
                home,
                L::Elsewhere,
            ),
            (
                "/applications/X.app/Contents/MacOS/agent",
                home,
                L::Elsewhere,
            ),
            (
                "/Applications/../tmp/X.app/Contents/MacOS/agent",
                home,
                L::Elsewhere,
            ),
            // `Path::components` drops an inner `.`: the same directory as /Applications.
            (
                "/Applications/./X.app/Contents/MacOS/agent",
                home,
                L::Applications,
            ),
            (
                "Applications/X.app/Contents/MacOS/agent",
                home,
                L::Elsewhere,
            ),
            ("/Users/u/target/debug/agent", home, L::NotBundled),
            (
                "/Applications/X.app/Contents/Resources/agent",
                home,
                L::NotBundled,
            ),
            (
                "/Applications/X.appx/Contents/MacOS/agent",
                home,
                L::NotBundled,
            ),
            ("/Applications/X.app/MacOS/agent", home, L::NotBundled),
        ];
        for (exe, home, want) in rows {
            assert_eq!(
                AppLocation::classify(Path::new(exe), home),
                want,
                "{exe} {home:?}"
            );
        }
        for exe in [
            "/",
            "/agent",
            "/Contents/MacOS/agent",
            "/X.app/Contents/MacOS/agent",
        ] {
            assert_ne!(
                AppLocation::classify(Path::new(exe), home),
                L::Applications,
                "{exe}"
            );
        }
    }

    /// The bundle's extension matches exactly: `.APP`, `.app.bak` and a bare `.app` are not
    /// bundles.
    #[test]
    fn classify_extension_exact() {
        for exe in [
            "/Applications/X.APP/Contents/MacOS/agent",
            "/Applications/X.app.bak/Contents/MacOS/agent",
            "/Applications/.app/Contents/MacOS/agent",
            "/Applications/X.App/Contents/MacOS/agent",
        ] {
            assert_eq!(
                AppLocation::classify(Path::new(exe), None),
                AppLocation::NotBundled,
                "{exe}"
            );
        }
    }

    /// The location tags (closed list).
    #[test]
    fn location_tags() {
        assert_eq!(AppLocation::Applications.tag(), "applications");
        assert_eq!(AppLocation::Elsewhere.tag(), "elsewhere");
        assert_eq!(AppLocation::NotBundled.tag(), "not_bundled");
    }

    /// The result's `Debug` carries the location tag, never a path.
    #[test]
    fn result_debug_has_location_tag() {
        let fake = Fake::new(1);
        let r = run(
            &fake,
            LoginItemRequest {
                epoch: WindowEpoch::next(),
                job: LoginItemJob::Read,
            },
        )
        .unwrap();
        let text = format!("{r:?}");
        assert!(text.contains("location: \"elsewhere\""), "{text}");
        assert!(!text.contains('/'), "{text}");
    }

    /// Each epoch differs from every earlier one.
    #[test]
    fn epochs_differ() {
        let a = WindowEpoch::next();
        let b = WindowEpoch::next();
        assert_ne!(a, b);
    }
}
