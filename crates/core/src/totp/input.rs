//! The parser of the TOTP secret the user pastes (task 019, Guard G1). The rules, in this order;
//! the first one broken is the result:
//!
//! 1. more than [`MAX_TOTP_INPUT`] bytes → `TooLong`;
//! 2. leading and trailing U+0020, `\t`, `\r`, `\n` are trimmed; nothing left → `Empty`;
//! 3. a text holding `:` is a link and must start with `otpauth://` (ASCII case-insensitive),
//!    else `NotSupportedLink`; any other text is a base32 key (rule 5) with SHA1 and 6 digits;
//! 4. a link: the type runs to the next `/` (none → `BadLink`): `totp` (ASCII case-insensitive)
//!    goes on, `hotp` → `Hotp`, every other type → `NotTotp`. The label (up to the first `?`) is
//!    ignored and never decoded. No `?` → `MissingSecret`. The query splits on `&`; each pair
//!    splits at its first `=` (the value may hold more `=`); an empty pair or a pair without `=`
//!    → `BadQuery`; the key must be one of `secret`, `algorithm`, `digits`, `period`, `issuer`
//!    (case-sensitive), else `UnknownParameter`; a key seen twice → `Duplicate`. Then: no
//!    `secret` → `MissingSecret`; its value by rule 5; `algorithm` `SHA1` / `SHA256` / `SHA512`
//!    (ASCII case-insensitive) else `BadAlgorithm`; `digits` exactly `6` or `8` else
//!    `BadDigits`; `period` exactly `30` else `BadPeriod`; `issuer` is ignored. No value is
//!    percent-decoded;
//! 5. a base32 key: every U+0020 and `-` removed, the trailing run of `=` dropped, upper-cased;
//!    a char outside `A`–`Z`, `2`–`7` → `BadBase32`; fewer than [`MIN_KEY_CHARS`] →
//!    `KeyTooShort`; more than [`MAX_KEY_CHARS`] → `KeyTooLong`; a length no base32 text can have
//!    (mod 8 ∈ {1, 3, 6}) → `BadBase32`. Trailing bits are not checked.
//!
//! Every buffer that holds key chars is zeroizing; an error names the rule, never the input.

use std::sync::LazyLock;

use data_encoding::Encoding;
use secrecy::SecretBox;
use secrecy::zeroize::Zeroizing;

use super::{Algorithm, Digits, TotpSecret};

/// The only `period` value accepted ([`super::PERIOD_SECS`]).
const PERIOD_TEXT: &str = "30";

/// The link scheme, compared ASCII case-insensitively.
const SCHEME: &str = "otpauth://";

/// The most bytes of input the parser reads.
pub const MAX_TOTP_INPUT: usize = 1024;
/// The fewest base32 chars of a key (80 bits).
pub const MIN_KEY_CHARS: usize = 16;
/// The most base32 chars of a key (80 bytes).
pub const MAX_KEY_CHARS: usize = 128;

/// Why an input was refused (closed list). It names the rule, never the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum TotpInputError {
    /// Nothing but whitespace.
    #[error("empty")]
    Empty,
    /// More than 1024 bytes.
    #[error("longer than 1024 bytes")]
    TooLong,
    /// A link that is not `otpauth://`.
    #[error("not an otpauth link")]
    NotSupportedLink,
    /// An `otpauth://hotp/` link.
    #[error("an HOTP link")]
    Hotp,
    /// An `otpauth://` link of a type other than `totp`.
    #[error("not a TOTP link")]
    NotTotp,
    /// An `otpauth://` link without `/` after its type.
    #[error("malformed link")]
    BadLink,
    /// An empty query pair, or one without `=`.
    #[error("malformed query")]
    BadQuery,
    /// A query key outside `secret`, `algorithm`, `digits`, `period`, `issuer`.
    #[error("unknown parameter")]
    UnknownParameter,
    /// A query key given twice.
    #[error("parameter given twice")]
    Duplicate,
    /// A link without `secret`.
    #[error("no secret")]
    MissingSecret,
    /// A char outside base32, or a length base32 cannot have.
    #[error("not base32")]
    BadBase32,
    /// Fewer than 16 base32 chars.
    #[error("key shorter than 16 characters")]
    KeyTooShort,
    /// More than 128 base32 chars.
    #[error("key longer than 128 characters")]
    KeyTooLong,
    /// An algorithm other than SHA1, SHA256, SHA512.
    #[error("unsupported algorithm")]
    BadAlgorithm,
    /// Digits other than 6 or 8.
    #[error("unsupported digits")]
    BadDigits,
    /// A period other than 30.
    #[error("unsupported period")]
    BadPeriod,
}

/// RFC 4648 base32 without padding, trailing bits not checked.
static BASE32: LazyLock<Option<Encoding>> = LazyLock::new(|| {
    let mut spec = data_encoding::BASE32_NOPAD.specification();
    spec.check_trailing_bits = false;
    spec.encoding().ok()
});

/// Parses `input` by the module's rules.
///
/// # Errors
///
/// The first rule broken.
pub fn parse_input(input: &str) -> Result<TotpSecret, TotpInputError> {
    if input.len() > MAX_TOTP_INPUT {
        return Err(TotpInputError::TooLong);
    }
    let text = input.trim_matches([' ', '\t', '\r', '\n']);
    if text.is_empty() {
        return Err(TotpInputError::Empty);
    }
    if !text.contains(':') {
        let key = base32_key(text)?;
        return Ok(TotpSecret::new(key, Algorithm::Sha1, Digits::Six));
    }
    let rest = match text.get(..SCHEME.len()) {
        Some(head) if head.eq_ignore_ascii_case(SCHEME) => &text[SCHEME.len()..],
        _ => return Err(TotpInputError::NotSupportedLink),
    };
    let Some((kind, after)) = rest.split_once('/') else {
        return Err(TotpInputError::BadLink);
    };
    if kind.eq_ignore_ascii_case("hotp") {
        return Err(TotpInputError::Hotp);
    }
    if !kind.eq_ignore_ascii_case("totp") {
        return Err(TotpInputError::NotTotp);
    }
    let Some((_label, query)) = after.split_once('?') else {
        return Err(TotpInputError::MissingSecret);
    };
    link_query(query)
}

/// The query of a `totp` link (rule 4).
fn link_query(query: &str) -> Result<TotpSecret, TotpInputError> {
    let mut secret = None;
    let mut algorithm = None;
    let mut digits = None;
    let mut period = None;
    // `issuer` is kept only to refuse a second one; its value is ignored.
    let mut issuer: Option<&str> = None;
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            return Err(TotpInputError::BadQuery);
        };
        let slot = match key {
            "secret" => &mut secret,
            "algorithm" => &mut algorithm,
            "digits" => &mut digits,
            "period" => &mut period,
            "issuer" => &mut issuer,
            _ => return Err(TotpInputError::UnknownParameter),
        };
        if slot.replace(value).is_some() {
            return Err(TotpInputError::Duplicate);
        }
    }
    let secret = secret.ok_or(TotpInputError::MissingSecret)?;
    let key = base32_key(secret)?;
    let algorithm = match algorithm {
        None => Algorithm::Sha1,
        Some(name) => Algorithm::parse(name).ok_or(TotpInputError::BadAlgorithm)?,
    };
    let digits = match digits {
        None | Some("6") => Digits::Six,
        Some("8") => Digits::Eight,
        Some(_) => return Err(TotpInputError::BadDigits),
    };
    if period.is_some_and(|p| p != PERIOD_TEXT) {
        return Err(TotpInputError::BadPeriod);
    }
    Ok(TotpSecret::new(key, algorithm, digits))
}

/// A base32 key (rule 5).
pub(super) fn base32_key(text: &str) -> Result<SecretBox<Vec<u8>>, TotpInputError> {
    let mut clean = Zeroizing::new(String::with_capacity(text.len()));
    for c in text.chars().filter(|c| *c != ' ' && *c != '-') {
        clean.push(c.to_ascii_uppercase());
    }
    let unpadded = clean.trim_end_matches('=');
    if !unpadded
        .bytes()
        .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b))
    {
        return Err(TotpInputError::BadBase32);
    }
    if unpadded.len() < MIN_KEY_CHARS {
        return Err(TotpInputError::KeyTooShort);
    }
    if unpadded.len() > MAX_KEY_CHARS {
        return Err(TotpInputError::KeyTooLong);
    }
    let encoding = BASE32.as_ref().ok_or(TotpInputError::BadBase32)?;
    let len = encoding
        .decode_len(unpadded.len())
        .map_err(|_| TotpInputError::BadBase32)?;
    let mut key = Zeroizing::new(vec![0u8; len]);
    let written = encoding
        .decode_mut(unpadded.as_bytes(), &mut key)
        .map_err(|_| TotpInputError::BadBase32)?;
    key.truncate(written);
    let bytes = std::mem::take(&mut *key);
    Ok(SecretBox::new(Box::new(bytes)))
}
