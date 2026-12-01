//! TOTP (task 019): the secret a Profile keeps in the Keychain, the parser of what the user
//! pastes ([`parse_input`]), the RFC 6238 code generator ([`code_at`]) and when to answer a code
//! prompt ([`plan_answer`]).
//!
//! A code is HOTP (RFC 4226) over `counter = floor(unix_secs / 30)`: HMAC-SHA1, -SHA256 or
//! -SHA512 of the counter's 8 big-endian bytes, dynamic truncation, `mod 10^digits`, zero-padded.
//! The period is always [`PERIOD_SECS`]; the digits are 6 or 8 ([`Digits`]).
//!
//! The key lives only in a [`TotpSecret`] (a `SecretBox<Vec<u8>>`, zeroized on drop) and in
//! zeroizing buffers while it is parsed, encoded or decoded; a code lives only in an
//! [`OtpCode`]. The HMAC hash states are zeroized on drop by the `zeroize` feature of `hmac` /
//! `sha1` / `sha2`, and [`code_at`] zeroizes the HMAC output after truncation; the key blocks the
//! `hmac` crate XORs with the inner / outer pads, and its inner hash, are not (Known limit 7).

mod input;
pub mod record;

#[cfg(test)]
mod tests;

use std::fmt;
use std::time::Duration;

use hmac::{KeyInit, Mac};
use secrecy::{ExposeSecret, SecretBox, SecretString};

use crate::ipc::OtpCode;

pub use input::{MAX_KEY_CHARS, MAX_TOTP_INPUT, MIN_KEY_CHARS, TotpInputError, parse_input};

/// The period of every code, in seconds (only `period=30` is accepted).
pub const PERIOD_SECS: u64 = 30;
/// [`PERIOD_SECS`] in milliseconds.
const PERIOD_MS: u64 = PERIOD_SECS * 1000;
/// With less than this many milliseconds left in the current period, the next period's code is
/// sent at its start.
pub const MIN_LEFT_MS: u64 = 3000;

/// The HMAC hash (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Algorithm {
    /// HMAC-SHA1 (the default).
    Sha1,
    /// HMAC-SHA256.
    Sha256,
    /// HMAC-SHA512.
    Sha512,
}

impl Algorithm {
    /// The `otpauth` / record name: `SHA1`, `SHA256` or `SHA512`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sha1 => "SHA1",
            Self::Sha256 => "SHA256",
            Self::Sha512 => "SHA512",
        }
    }

    /// The algorithm named `name`, compared ASCII case-insensitively; `None` for every other name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Sha1, Self::Sha256, Self::Sha512]
            .into_iter()
            .find(|a| a.name().eq_ignore_ascii_case(name))
    }
}

/// How many digits a code has (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Digits {
    /// 6 digits (the default).
    Six,
    /// 8 digits.
    Eight,
}

impl Digits {
    /// The number of digits.
    #[must_use]
    pub const fn count(self) -> u8 {
        match self {
            Self::Six => 6,
            Self::Eight => 8,
        }
    }

    /// `6` → `Six`, `8` → `Eight`; `None` for every other number.
    #[must_use]
    pub const fn of(n: u8) -> Option<Self> {
        match n {
            6 => Some(Self::Six),
            8 => Some(Self::Eight),
            _ => None,
        }
    }

    const fn modulus(self) -> u32 {
        match self {
            Self::Six => 1_000_000,
            Self::Eight => 100_000_000,
        }
    }
}

/// A TOTP key with its parameters. Its only constructors are [`parse_input`] and
/// [`record::decode`]. `Debug` prints `TotpSecret([REDACTED])`; it has no `Clone`, `Display`
/// or serde impl.
pub struct TotpSecret {
    key: SecretBox<Vec<u8>>,
    algorithm: Algorithm,
    digits: Digits,
}

impl TotpSecret {
    pub(crate) const fn new(key: SecretBox<Vec<u8>>, algorithm: Algorithm, digits: Digits) -> Self {
        Self {
            key,
            algorithm,
            digits,
        }
    }

    /// The HMAC hash.
    #[must_use]
    pub const fn algorithm(&self) -> Algorithm {
        self.algorithm
    }

    /// The number of digits.
    #[must_use]
    pub const fn digits(&self) -> Digits {
        self.digits
    }

    pub(crate) fn key(&self) -> &[u8] {
        self.key.expose_secret()
    }
}

impl fmt::Debug for TotpSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TotpSecret([REDACTED])")
    }
}

/// The counter of `unix_secs`: `unix_secs / 30`.
#[must_use]
pub const fn counter_at(unix_secs: u64) -> u64 {
    unix_secs / PERIOD_SECS
}

/// When to answer a code prompt and with which counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnswerPlan {
    /// How long to wait first (zero: answer now).
    pub wait: Duration,
    /// The counter of the code to send.
    pub counter: u64,
}

/// The answer at `unix_ms` (milliseconds since the Unix epoch): with `left = 30 000 − (unix_ms mod
/// 30 000)` ms left in the period, `left < 3000` → wait `left` ms and send the next period's code;
/// otherwise send the current period's code now.
#[must_use]
pub const fn plan_answer(unix_ms: u64) -> AnswerPlan {
    let counter = unix_ms / PERIOD_MS;
    let left = PERIOD_MS - unix_ms % PERIOD_MS;
    if left < MIN_LEFT_MS {
        AnswerPlan {
            wait: Duration::from_millis(left),
            counter: counter + 1,
        }
    } else {
        AnswerPlan {
            wait: Duration::ZERO,
            counter,
        }
    }
}

/// The HMAC of `msg` under `key` with `D`, truncated to its 31-bit dynamic value (RFC 4226 §5.3).
fn truncated<D>(key: &[u8], msg: &[u8]) -> u32
where
    hmac::Hmac<D>: KeyInit + Mac,
    D: hmac::EagerHash,
{
    // Every key length is valid for HMAC (a longer key is hashed); `new_from_slice` cannot fail.
    let Ok(mut mac) = <hmac::Hmac<D> as KeyInit>::new_from_slice(key) else {
        return 0;
    };
    mac.update(msg);
    // `finalize()` is a `CtOutput` (zeroized on drop); `into_bytes` copies it, so the copy is
    // wiped by `truncate_and_wipe`.
    let mut out = mac.finalize().into_bytes();
    truncate_and_wipe(out.as_mut_slice())
}

/// The 31-bit dynamic value of the HMAC output `out` (RFC 4226 §5.3); `out` is zeroized before
/// it returns.
fn truncate_and_wipe(out: &mut [u8]) -> u32 {
    let offset = usize::from(out.last().copied().unwrap_or(0) & 0x0f);
    let b = |i: usize| u32::from(out.get(offset + i).copied().unwrap_or(0));
    let value = ((b(0) & 0x7f) << 24) | (b(1) << 16) | (b(2) << 8) | b(3);
    secrecy::zeroize::Zeroize::zeroize(out);
    value
}

/// The code of `secret` for `counter` (RFC 4226 over the counter's 8 big-endian bytes).
///
/// # Panics
///
/// Never: the 6 or 8 ASCII digits it builds always pass the code rule.
#[must_use]
pub fn code_at(secret: &TotpSecret, counter: u64) -> OtpCode {
    let msg = counter.to_be_bytes();
    let value = match secret.algorithm {
        Algorithm::Sha1 => truncated::<sha1::Sha1>(secret.key(), &msg),
        Algorithm::Sha256 => truncated::<sha2::Sha256>(secret.key(), &msg),
        Algorithm::Sha512 => truncated::<sha2::Sha512>(secret.key(), &msg),
    } % secret.digits.modulus();
    let width = usize::from(secret.digits.count());
    let mut text = String::with_capacity(width);
    let mut rest = value;
    let mut digits = [b'0'; 8];
    for slot in digits[..width].iter_mut().rev() {
        // `rest % 10` is below 10, so the cast is exact.
        #[allow(clippy::cast_possible_truncation, reason = "a value below 10")]
        let d = (rest % 10) as u8;
        *slot = b'0' + d;
        rest /= 10;
    }
    for &d in &digits[..width] {
        text.push(char::from(d));
    }
    secrecy::zeroize::Zeroize::zeroize(&mut digits);
    #[allow(
        clippy::expect_used,
        reason = "6 or 8 ASCII digits always pass the code rule (1..=64 bytes in 0x21..=0x7E)"
    )]
    OtpCode::parse(SecretString::from(text)).expect("6 or 8 ASCII digits pass the code rule")
}
