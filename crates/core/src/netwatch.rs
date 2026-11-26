//! The network path the Agent watches (task 014): a sample of the primary interface, its
//! classification, and a debounce that turns samples into [`NetEvent`]s. Pure: no OS call and
//! no clock of its own (every call takes the monotonic `now`).
//!
//! The platform adapter reads `PrimaryInterface` and `Router` of `State:/Network/Global/IPv4`
//! and `…/IPv6` and builds a [`PathSample`] with [`PathSample::from_globals`]. Classification of
//! one side (closed): a name that fails [`InterfaceName::parse`] → `Invalid`; `en` followed by
//! 1..=3 ASCII digits → `Physical` (with the router, `None` when missing or not an IP address);
//! every other valid name (tunnel and virtual interfaces such as `utun`, `ppp`, `ipsec`, `tun`,
//! `tap`, `gif`, `stf`, `feth`, `bridge`, `awdl`, `lo`) → `Ignored`. The two sides combine by the
//! closed table of [`PathSample::from_globals`].
//!
//! [`Debounce`] (closed table; `Ignored` and `Invalid` samples change nothing and open no
//! window):
//!
//! | baseline | event | result |
//! | --- | --- | --- |
//! | unset | first `NoPrimary` | baseline `Offline`, `Lost` at once |
//! | unset | first `Physical(a)` | baseline `Online(a)`, nothing |
//! | set | a sample, no window open | a window until `now + DEBOUNCE`, settled = the sample |
//! | set | a sample, window open, `now < until` | settled = the sample |
//! | set | a sample, window open, `now ≥ until` | the window closes first (rows below), then a new one opens |
//! | `Online(a)` | close, settled `Physical(b)`, `b ≠ a` | `Changed`, baseline `Online(b)` |
//! | `Online(a)` | close, settled `Physical(a)` | nothing |
//! | `Online(a)` | close, settled `NoPrimary` | `Lost`, baseline `Offline` |
//! | `Offline` | close, settled `Physical(b)` | `Back`, baseline `Online(b)` |
//! | `Offline` | close, settled `NoPrimary` | nothing |
//!
//! On macOS, `Instant` (and tokio's timer) don't advance while the Mac sleeps: a window opened
//! before sleep closes `DEBOUNCE` of awake time later. The Reconnect policy's budget uses wall
//! time, so time asleep never counts toward it.

use std::net::IpAddr;
use std::time::{Duration, Instant};

/// The debounce window.
pub const DEBOUNCE: Duration = Duration::from_secs(2);

/// The longest interface name (`IFNAMSIZ` 16 minus the terminating NUL).
pub const MAX_INTERFACE_NAME: usize = 15;

/// A BSD interface name: 1..=15 ASCII letters and digits.
#[derive(Clone, PartialEq, Eq)]
pub struct InterfaceName(String);

impl InterfaceName {
    /// The name, when it is 1..=[`MAX_INTERFACE_NAME`] ASCII letters and digits.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        let ok = !name.is_empty()
            && name.len() <= MAX_INTERFACE_NAME
            && name.bytes().all(|b| b.is_ascii_alphanumeric());
        ok.then(|| Self(name.to_owned()))
    }

    /// `en` followed by 1..=3 ASCII digits (Ethernet and Wi-Fi on macOS).
    #[must_use]
    pub fn is_physical(&self) -> bool {
        self.0.strip_prefix("en").is_some_and(|digits| {
            (1..=3).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
        })
    }
}

/// Prints only `Physical` / `Other`, never the name (logs carry kinds only).
impl std::fmt::Debug for InterfaceName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.is_physical() {
            "InterfaceName(physical)"
        } else {
            "InterfaceName(other)"
        })
    }
}

/// The primary interface and its router.
#[derive(Clone, PartialEq, Eq)]
pub struct Primary {
    /// The interface.
    pub interface: InterfaceName,
    /// The router, when the store names a valid IP address.
    pub router: Option<IpAddr>,
}

/// Prints no name and no address.
impl std::fmt::Debug for Primary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Primary")
            .field("interface", &self.interface)
            .field("router", &self.router.map(|_| "<set>"))
            .finish()
    }
}

/// One reading of the network path (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathSample {
    /// No primary interface on IPv4 or IPv6.
    NoPrimary,
    /// A primary interface on the allow-list.
    Physical(Primary),
    /// A primary interface off the allow-list (a tunnel or virtual interface).
    Ignored,
    /// A primary interface name that failed the parse.
    Invalid,
}

impl PathSample {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::NoPrimary => "no_primary",
            Self::Physical(_) => "physical",
            Self::Ignored => "ignored",
            Self::Invalid => "invalid",
        }
    }

    /// One side's sample: `None` (absent) or its classification (module docs).
    fn side(side: Option<(&str, Option<&str>)>) -> Option<Self> {
        let (name, router) = side?;
        let Some(interface) = InterfaceName::parse(name) else {
            return Some(Self::Invalid);
        };
        if !interface.is_physical() {
            return Some(Self::Ignored);
        }
        let router = router.and_then(|r| r.parse::<IpAddr>().ok());
        Some(Self::Physical(Primary { interface, router }))
    }

    /// The sample of the two globals, each `None` or `(PrimaryInterface, Router)` (closed
    /// table): both absent → `NoPrimary`; a `Physical` IPv4 side wins, else a `Physical` IPv6
    /// side; else `Invalid` when either side is; else `Ignored`.
    #[must_use]
    pub fn from_globals(
        v4: Option<(&str, Option<&str>)>,
        v6: Option<(&str, Option<&str>)>,
    ) -> Self {
        match (Self::side(v4), Self::side(v6)) {
            (None, None) => Self::NoPrimary,
            (Some(p @ Self::Physical(_)), _) | (_, Some(p @ Self::Physical(_))) => p,
            (Some(Self::Invalid), _) | (_, Some(Self::Invalid)) => Self::Invalid,
            (
                Some(Self::Ignored | Self::NoPrimary) | None,
                Some(Self::Ignored | Self::NoPrimary) | None,
            ) => Self::Ignored,
        }
    }
}

/// The longest XML property list [`plist_top_string`] reads (a global IPv4 / IPv6 dictionary is
/// a few hundred bytes).
pub const MAX_PLIST_XML: usize = 64 * 1024;

/// The `<string>` value of `key` in the top-level `<dict>` of an XML property list (the form
/// `CFPropertyListCreateData` writes for a dynamic-store value); `None` when the document is
/// larger than [`MAX_PLIST_XML`], has no top-level `<dict>`, lacks the key at the top level, or
/// its value is not a `<string>`. Keys and values inside nested elements are skipped. The value is
/// returned as written (an XML-escaped value fails [`InterfaceName::parse`] and the IP parse).
#[must_use]
pub fn plist_top_string<'a>(xml: &'a str, key: &str) -> Option<&'a str> {
    if xml.len() > MAX_PLIST_XML {
        return None;
    }
    let mut rest = xml;
    let mut depth = 0usize;
    let mut want_value = false;
    while let Some(open) = rest.find('<') {
        let after = &rest[open + 1..];
        let close = after.find('>')?;
        let tag = &after[..close];
        let tail = &after[close + 1..];
        match tag {
            "dict" | "array" => {
                depth += 1;
                want_value = false;
                rest = tail;
            }
            "/dict" | "/array" => {
                depth = depth.checked_sub(1)?;
                rest = tail;
            }
            "key" if depth == 1 => {
                let end = tail.find("</key>")?;
                want_value = &tail[..end] == key;
                rest = &tail[end + "</key>".len()..];
            }
            "string" if depth == 1 && want_value => {
                let end = tail.find("</string>")?;
                return Some(&tail[..end]);
            }
            _ => {
                if depth == 1
                    && !tag.starts_with('/')
                    && !tag.starts_with('?')
                    && !tag.starts_with('!')
                {
                    // Any other value element of the top-level dict ends the wait for this key.
                    want_value = false;
                }
                rest = tail;
            }
        }
    }
    None
}

/// What the debounce reports (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetEvent {
    /// The path changed with a network on both sides.
    Changed,
    /// No network is left.
    Lost,
    /// A network returned.
    Back,
}

impl NetEvent {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::Lost => "lost",
            Self::Back => "back",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Baseline {
    Online(Primary),
    Offline,
}

/// A relevant sample: no network, or a physical primary.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Settled {
    None,
    Some(Primary),
}

/// The fixed-window debounce of the module docs.
#[derive(Debug, Clone, Default)]
pub struct Debounce {
    baseline: Option<Baseline>,
    window: Option<(Instant, Settled)>,
}

impl Debounce {
    /// A debounce with no baseline.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            baseline: None,
            window: None,
        }
    }

    /// When the open window closes; `None` with no window.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.window.as_ref().map(|(until, _)| *until)
    }

    /// Takes one sample at `now`; returns the event it (or the window it closed) yields.
    pub fn sample(&mut self, sample: PathSample, now: Instant) -> Option<NetEvent> {
        let settled = match sample {
            PathSample::NoPrimary => Settled::None,
            PathSample::Physical(p) => Settled::Some(p),
            PathSample::Ignored | PathSample::Invalid => return None,
        };
        let Some(_) = self.baseline else {
            return match settled {
                Settled::None => {
                    self.baseline = Some(Baseline::Offline);
                    Some(NetEvent::Lost)
                }
                Settled::Some(p) => {
                    self.baseline = Some(Baseline::Online(p));
                    None
                }
            };
        };
        let closed = self.poll(now);
        match &mut self.window {
            Some((_, current)) => *current = settled,
            None => self.window = Some((now + DEBOUNCE, settled)),
        }
        closed
    }

    /// Closes the window when `now` reached its end; returns its event.
    pub fn poll(&mut self, now: Instant) -> Option<NetEvent> {
        let (until, _) = self.window.as_ref()?;
        if now < *until {
            return None;
        }
        let (_, settled) = self.window.take()?;
        let baseline = self.baseline.take()?;
        let (next, event) = match (baseline, settled) {
            (Baseline::Online(a), Settled::Some(b)) => {
                let event = (a != b).then_some(NetEvent::Changed);
                (Baseline::Online(b), event)
            }
            (Baseline::Online(_), Settled::None) => (Baseline::Offline, Some(NetEvent::Lost)),
            (Baseline::Offline, Settled::Some(b)) => (Baseline::Online(b), Some(NetEvent::Back)),
            (Baseline::Offline, Settled::None) => (Baseline::Offline, None),
        };
        self.baseline = Some(next);
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phys(name: &str, router: Option<&str>) -> PathSample {
        PathSample::from_globals(Some((name, router)), None)
    }

    fn primary(name: &str, router: Option<&str>) -> Primary {
        Primary {
            interface: InterfaceName::parse(name).unwrap(),
            router: router.map(|r| r.parse().unwrap()),
        }
    }

    /// T-F2a / G3: the classification of one side and the combination table.
    #[test]
    fn path_sample_classify_table() {
        for name in ["en0", "en12", "en123"] {
            assert_eq!(
                phys(name, Some("192.168.1.1")),
                PathSample::Physical(primary(name, Some("192.168.1.1"))),
                "{name}"
            );
        }
        // A name defined in this test (`zz9`) is not on the allow-list either.
        for name in [
            "en1234", "en", "enx", "utun3", "ppp0", "ipsec0", "tun0", "tap0", "gif0", "stf0",
            "feth0", "bridge0", "awdl0", "lo0", "zz9",
        ] {
            assert_eq!(phys(name, None), PathSample::Ignored, "{name}");
        }
        let sixteen = "a".repeat(16);
        let fifteen = "a".repeat(15);
        for name in ["", "x;rm", sixteen.as_str(), "énp0", "en 0", "en0\n"] {
            assert_eq!(phys(name, None), PathSample::Invalid, "{name:?}");
        }
        assert_eq!(phys(&fifteen, None), PathSample::Ignored);
        for (router, want) in [
            (Some("192.168.1.1"), Some("192.168.1.1")),
            (Some("2001:db8::1"), Some("2001:db8::1")),
            (Some("fe80::1%en0"), None),
            (Some("garbage"), None),
            (None, None),
        ] {
            assert_eq!(
                phys("en0", router),
                PathSample::Physical(primary("en0", want)),
                "{router:?}"
            );
        }
        let en0 = Some(("en0", None));
        let en1 = Some(("en1", None));
        let utun = Some(("utun3", None));
        let bad = Some(("x;rm", None));
        let cases = [
            (None, None, PathSample::NoPrimary),
            (en0, en1, PathSample::Physical(primary("en0", None))),
            (None, en1, PathSample::Physical(primary("en1", None))),
            (utun, en1, PathSample::Physical(primary("en1", None))),
            (bad, en1, PathSample::Physical(primary("en1", None))),
            (bad, None, PathSample::Invalid),
            (bad, utun, PathSample::Invalid),
            (None, bad, PathSample::Invalid),
            (utun, bad, PathSample::Invalid),
            (utun, None, PathSample::Ignored),
            (utun, utun, PathSample::Ignored),
            (None, utun, PathSample::Ignored),
        ];
        for (v4, v6, want) in cases {
            assert_eq!(PathSample::from_globals(v4, v6), want, "{v4:?} {v6:?}");
        }
    }

    /// Logs carry kinds only: `Debug` prints neither the name nor the router.
    #[test]
    fn sample_debug_holds_no_name_or_address() {
        let text = format!("{:?}", phys("en0", Some("192.168.77.1")));
        assert!(!text.contains("en0") && !text.contains("192.168"), "{text}");
        let text = format!("{:?}", primary("en5", None));
        assert!(!text.contains("en5"), "{text}");
    }

    /// T-F2b: each row of table D.
    #[test]
    fn debounce_outcome_table() {
        let t0 = Instant::now();
        let a = || phys("en0", Some("10.0.0.1"));
        let b = || phys("en1", Some("10.0.0.1"));
        let none = || PathSample::NoPrimary;
        let close = |d: &mut Debounce| d.poll(t0 + DEBOUNCE);
        // First sample.
        let mut d = Debounce::new();
        assert_eq!(d.sample(none(), t0), Some(NetEvent::Lost));
        assert_eq!(d.deadline(), None);
        let mut d = Debounce::new();
        assert_eq!(d.sample(a(), t0), None);
        assert_eq!(d.deadline(), None);
        // Ignored and Invalid change nothing and open no window, also as a first sample.
        let mut d = Debounce::new();
        assert_eq!(d.sample(PathSample::Ignored, t0), None);
        assert_eq!(d.sample(PathSample::Invalid, t0), None);
        assert_eq!(d.deadline(), None);
        assert_eq!(d.sample(none(), t0), Some(NetEvent::Lost));
        let rows: [(PathSample, &[PathSample], Option<NetEvent>); 7] = [
            (a(), &[b()], Some(NetEvent::Changed)),
            (a(), &[b(), a()], None),
            (
                a(),
                &[phys("en0", Some("10.0.0.2"))],
                Some(NetEvent::Changed),
            ),
            (a(), &[none()], Some(NetEvent::Lost)),
            (a(), &[none(), a()], None),
            (none(), &[b()], Some(NetEvent::Back)),
            (none(), &[b(), none()], None),
        ];
        for (base, samples, want) in rows {
            let mut d = Debounce::new();
            d.sample(base.clone(), t0);
            for s in samples {
                assert_eq!(d.sample(s.clone(), t0), None);
                assert_eq!(d.sample(PathSample::Ignored, t0), None);
            }
            assert_eq!(d.deadline(), Some(t0 + DEBOUNCE));
            assert_eq!(close(&mut d), want, "{base:?} {samples:?}");
            assert_eq!(d.deadline(), None);
        }
        // An unchanged baseline after `A → B → A`: a later `B` is a change again.
        let mut d = Debounce::new();
        d.sample(a(), t0);
        d.sample(b(), t0);
        d.sample(a(), t0);
        close(&mut d);
        d.sample(b(), t0 + DEBOUNCE);
        assert_eq!(d.poll(t0 + DEBOUNCE * 2), Some(NetEvent::Changed));
        assert_eq!(NetEvent::Back.kind(), "back");
    }

    /// The dynamic-store reading: top-level keys only, `<string>` values only, size cap.
    #[test]
    fn plist_top_string_table() {
        let doc = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Nested</key>
	<dict>
		<key>PrimaryInterface</key>
		<string>utun9</string>
	</dict>
	<key>PrimaryInterface</key>
	<string>en0</string>
	<key>Flag</key>
	<true/>
	<key>Router</key>
	<string>192.168.1.1</string>
	<key>Count</key>
	<integer>3</integer>
</dict>
</plist>"#;
        assert_eq!(plist_top_string(doc, "PrimaryInterface"), Some("en0"));
        assert_eq!(plist_top_string(doc, "Router"), Some("192.168.1.1"));
        assert_eq!(plist_top_string(doc, "Flag"), None);
        assert_eq!(plist_top_string(doc, "Count"), None);
        assert_eq!(plist_top_string(doc, "Missing"), None);
        assert_eq!(
            plist_top_string("<plist><string>en0</string></plist>", "x"),
            None
        );
        assert_eq!(plist_top_string("<dict><key>A</key><string>v", "A"), None);
        assert_eq!(plist_top_string("</dict><dict>", "A"), None);
        let big = format!(
            "<dict><key>A</key><string>v</string>{}</dict>",
            " ".repeat(MAX_PLIST_XML)
        );
        assert_eq!(plist_top_string(&big, "A"), None);
        let escaped = "<dict><key>PrimaryInterface</key><string>en&amp;0</string></dict>";
        let name = plist_top_string(escaped, "PrimaryInterface").unwrap();
        assert_eq!(phys(name, None), PathSample::Invalid);
    }

    /// T-F2c / §8: two changes 1.999 s apart → one event; 2.000 s apart → two.
    #[test]
    fn debounce_merges_within_window_boundaries() {
        let t0 = Instant::now();
        let mut d = Debounce::new();
        d.sample(phys("en0", None), t0);
        assert_eq!(d.sample(phys("en1", None), t0), None);
        assert_eq!(
            d.sample(phys("en2", None), t0 + Duration::from_millis(1999)),
            None
        );
        assert_eq!(d.poll(t0 + Duration::from_millis(1999)), None);
        assert_eq!(d.poll(t0 + DEBOUNCE), Some(NetEvent::Changed));
        assert_eq!(d.poll(t0 + DEBOUNCE * 3), None);

        let mut d = Debounce::new();
        d.sample(phys("en0", None), t0);
        assert_eq!(d.sample(phys("en1", None), t0), None);
        assert_eq!(
            d.sample(phys("en2", None), t0 + DEBOUNCE),
            Some(NetEvent::Changed)
        );
        assert_eq!(d.deadline(), Some(t0 + DEBOUNCE * 2));
        assert_eq!(d.poll(t0 + DEBOUNCE * 2), Some(NetEvent::Changed));
    }
}
