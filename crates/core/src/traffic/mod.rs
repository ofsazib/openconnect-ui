//! The Tunnel's traffic counters (task 027): the interface-table port, the choice of the Tunnel's
//! interface, the byte accumulation and the menu's counter text. OS-neutral: the Agent's
//! `platform::ifstats` implements [`InterfaceTable`] with `getifaddrs`.
//!
//! [`find_sample`] picks the first entry whose name passes [`IfName::parse`] (exactly `utun`
//! followed by 1 to 5 ASCII digits; every other name is refused), whose addresses hold the
//! assigned IP, and which carries counters.
//!
//! The counters are 32 bit. [`Counter::observe`] adds `new − last` modulo 2³² per direction while
//! the same interface is seen; the first sample of a session adds its raw value for a reattached
//! session and nothing for a fresh one (the baseline: counters start at zero at `Connected`); a
//! missing interface keeps the totals and the next one found is a new baseline, as is an
//! interface of another name.
//!
//! [`format_bytes`]: decimal units (1 KB = 1000 B): `B` as a whole number below 1000, else `KB`,
//! `MB` or `GB` with one decimal rounded half up; a value that rounds to 1000.0 of a unit moves to
//! the next one; `GB` is the last unit.
//!
//! [`format_bytes_binary`] (the popover card, task 045.02): base 1024: `B` as a whole number
//! below 1024, else `KB`, `MB`, `GB` or `TB` with one decimal rounded half up; a value that
//! rounds to 1024.0 of a unit moves to the next one; `TB` is the last unit.

#[cfg(test)]
mod tests;

use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

/// How often the counters are read while connected.
pub const POLL_STEP: Duration = Duration::from_secs(5);

/// An interface's byte counters as the OS reports them (32 bit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RawCounters {
    /// Bytes received.
    pub rx: u32,
    /// Bytes sent.
    pub tx: u32,
}

/// One interface as the platform reports it: its name, its addresses and its counters (`None`
/// when the OS gave none). `Debug` prints the name, the number of addresses and the counters.
#[derive(Clone, PartialEq, Eq)]
pub struct IfEntry {
    /// The interface name.
    pub name: String,
    /// Its addresses.
    pub addrs: Vec<IpAddr>,
    /// Its counters.
    pub counters: Option<RawCounters>,
}

impl fmt::Debug for IfEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IfEntry")
            .field("name", &self.name)
            .field("addrs", &self.addrs.len())
            .field("counters", &self.counters)
            .finish()
    }
}

/// A Tunnel interface name: exactly `utun` followed by 1 to 5 ASCII digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfName(String);

impl IfName {
    /// `Some` only for `utun` followed by 1 to 5 ASCII digits; `None` for every other name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        let digits = name.strip_prefix("utun")?;
        (!digits.is_empty() && digits.len() <= 5 && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| Self(name.to_owned()))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One reading of the Tunnel's interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfSample {
    /// The interface.
    pub name: IfName,
    /// Its counters.
    pub counters: RawCounters,
}

/// A failed read of the interface table (closed list); carries the errno only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IfError {
    /// The OS call failed with this errno.
    #[error("the interface table could not be read (errno {0})")]
    Os(i32),
}

/// The port to the OS interface table.
pub trait InterfaceTable: Send + Sync {
    /// Every interface with its addresses and counters.
    ///
    /// # Errors
    /// When the OS call fails.
    fn entries(&self) -> Result<Vec<IfEntry>, IfError>;
}

/// The reading of the Tunnel interface holding `ip` (module docs), or `None`.
#[must_use]
pub fn find_sample(entries: &[IfEntry], ip: IpAddr) -> Option<IfSample> {
    entries.iter().find_map(|e| {
        let name = IfName::parse(&e.name)?;
        let counters = e.counters?;
        e.addrs.contains(&ip).then_some(IfSample { name, counters })
    })
}

/// Bytes since the session's start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Totals {
    /// Bytes received.
    pub bytes_in: u64,
    /// Bytes sent.
    pub bytes_out: u64,
}

/// A session's byte accumulation (module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counter {
    totals: Totals,
    last: Option<IfSample>,
    from_zero_first: bool,
}

impl Counter {
    /// A counter for a new session; `from_zero_first` for a reattached one.
    #[must_use]
    pub const fn new(from_zero_first: bool) -> Self {
        Self {
            totals: Totals {
                bytes_in: 0,
                bytes_out: 0,
            },
            last: None,
            from_zero_first,
        }
    }

    /// Takes one reading (`None`: no interface found).
    pub fn observe(&mut self, sample: Option<IfSample>) {
        let Some(sample) = sample else {
            self.last = None;
            return;
        };
        match (&self.last, self.from_zero_first) {
            (Some(last), _) if last.name == sample.name => {
                let d_in = sample.counters.rx.wrapping_sub(last.counters.rx);
                let d_out = sample.counters.tx.wrapping_sub(last.counters.tx);
                self.add(u64::from(d_in), u64::from(d_out));
            }
            (None, true) => {
                self.add(u64::from(sample.counters.rx), u64::from(sample.counters.tx));
            }
            // Another interface, or a fresh session's first reading: a baseline.
            _ => {}
        }
        self.from_zero_first = false;
        self.last = Some(sample);
    }

    fn add(&mut self, d_in: u64, d_out: u64) {
        self.totals.bytes_in = self.totals.bytes_in.saturating_add(d_in);
        self.totals.bytes_out = self.totals.bytes_out.saturating_add(d_out);
    }

    /// The totals so far.
    #[must_use]
    pub const fn totals(&self) -> Totals {
        self.totals
    }
}

/// `n` bytes as text (module docs).
#[must_use]
pub fn format_bytes(n: u64) -> String {
    if n < 1000 {
        return format!("{n} B");
    }
    let n = u128::from(n);
    let units: [(u128, &str); 3] = [(1_000, "KB"), (1_000_000, "MB"), (1_000_000_000, "GB")];
    let mut text = String::new();
    for (i, (base, unit)) in units.iter().enumerate() {
        let tenths = (n * 10 + base / 2) / base;
        if tenths < 10_000 || i == units.len() - 1 {
            text = format!("{}.{} {unit}", tenths / 10, tenths % 10);
            break;
        }
    }
    text
}

/// `n` bytes as text in base 1024 (module docs; task 045.02).
#[must_use]
pub fn format_bytes_binary(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let n = u128::from(n);
    let units: [(u128, &str); 4] = [
        (1 << 10, "KB"),
        (1 << 20, "MB"),
        (1 << 30, "GB"),
        (1 << 40, "TB"),
    ];
    let mut text = String::new();
    for (i, (base, unit)) in units.iter().enumerate() {
        let tenths = (n * 10 + base / 2) / base;
        if tenths < 10_240 || i == units.len() - 1 {
            text = format!("{}.{} {unit}", tenths / 10, tenths % 10);
            break;
        }
    }
    text
}

/// The popover card's traffic line (task 045.02): `↑ <sent>  ↓ <received>`, in
/// [`format_bytes_binary`] units.
#[must_use]
pub fn card_traffic_text(t: Totals) -> String {
    format!(
        "↑ {}  ↓ {}",
        format_bytes_binary(t.bytes_out),
        format_bytes_binary(t.bytes_in)
    )
}

/// The card traffic line's AccessKit label (task 045.02): `Sent <sent>, received <received>`.
#[must_use]
pub fn card_traffic_label(t: Totals) -> String {
    format!(
        "Sent {}, received {}",
        format_bytes_binary(t.bytes_out),
        format_bytes_binary(t.bytes_in)
    )
}

/// What the menu's counter line shows (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterLine {
    /// `—`: no reading yet, or the last one found no interface.
    Dash,
    /// The totals.
    Totals(Totals),
}

impl CounterLine {
    /// The line's text ([`traffic_text`]).
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::Dash => traffic_text(None),
            Self::Totals(t) => traffic_text(Some(t)),
        }
    }
}

/// The counter line: `↓ <in>  ↑ <out>`, or `—` without a reading.
#[must_use]
pub fn traffic_text(totals: Option<Totals>) -> String {
    totals.map_or_else(
        || "—".to_owned(),
        |t| {
            format!(
                "↓ {}  ↑ {}",
                format_bytes(t.bytes_in),
                format_bytes(t.bytes_out)
            )
        },
    )
}
