//! The Keychain data of a TOTP item (task 019, Guard G3): the JSON record
//! `{"v":1,"secret":"<base32, no padding>","algorithm":"SHA1"|"SHA256"|"SHA512","digits":6|8}`,
//! at most [`MAX_RECORD_BYTES`] bytes.
//!
//! [`encode`] writes the base32 text with `encode_append` into a `Zeroizing<String>` and the JSON
//! into a zeroizing buffer of fixed capacity that never grows. [`decode`] accepts only the exact
//! bytes [`encode`] writes: it reads `secret` into a `Zeroizing<String>`, re-checks it, the
//! algorithm and the digits by the input parser's rules, then re-encodes the result and refuses
//! the input unless it equals those bytes (so no array form, escape, lower-case secret,
//! whitespace or key order other than [`encode`]'s passes); every refusal is
//! [`CredentialError::InvalidTotp`].

use secrecy::zeroize::Zeroizing;
use serde::{Deserialize, Serialize};

use super::input::base32_key;
use super::{Algorithm, Digits, TotpSecret};
use crate::credentials::CredentialError;
use crate::ipc::frame::NoGrow;

/// The most bytes a record holds.
pub const MAX_RECORD_BYTES: usize = 512;
/// The record version this build writes and reads.
const VERSION: u8 = 1;

#[derive(Serialize)]
struct Out<'a> {
    v: u8,
    secret: &'a str,
    algorithm: &'static str,
    digits: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct In {
    v: u8,
    secret: Zeroizing<String>,
    algorithm: String,
    digits: u8,
}

/// The record of `secret`, in a zeroizing buffer of capacity [`MAX_RECORD_BYTES`].
///
/// # Errors
///
/// [`CredentialError::InvalidTotp`] when the record would exceed [`MAX_RECORD_BYTES`] (a key of
/// at most 80 bytes never does).
pub fn encode(secret: &TotpSecret) -> Result<Zeroizing<Vec<u8>>, CredentialError> {
    let mut base32 = Zeroizing::new(String::with_capacity(MAX_RECORD_BYTES));
    data_encoding::BASE32_NOPAD.encode_append(secret.key(), &mut base32);
    let mut out = Zeroizing::new(Vec::with_capacity(MAX_RECORD_BYTES));
    let record = Out {
        v: VERSION,
        secret: &base32,
        algorithm: secret.algorithm().name(),
        digits: secret.digits().count(),
    };
    serde_json::to_writer(NoGrow(&mut out), &record).map_err(|_| CredentialError::InvalidTotp)?;
    Ok(out)
}

/// The secret in `bytes`, re-checked by the parser's rules.
///
/// # Errors
///
/// [`CredentialError::InvalidTotp`] for more than [`MAX_RECORD_BYTES`] bytes, bytes that are not
/// the record's JSON (unknown, missing or mistyped fields), `v` other than 1, a secret,
/// algorithm or digits the parser refuses, or bytes other than what [`encode`] writes for the
/// decoded secret.
pub fn decode(bytes: &[u8]) -> Result<TotpSecret, CredentialError> {
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(CredentialError::InvalidTotp);
    }
    let record: In = serde_json::from_slice(bytes).map_err(|_| CredentialError::InvalidTotp)?;
    if record.v != VERSION || record.secret.contains(['=', ' ', '-']) {
        return Err(CredentialError::InvalidTotp);
    }
    let algorithm = Algorithm::parse(&record.algorithm)
        .filter(|a| a.name() == record.algorithm)
        .ok_or(CredentialError::InvalidTotp)?;
    let digits = Digits::of(record.digits).ok_or(CredentialError::InvalidTotp)?;
    let key = base32_key(&record.secret).map_err(|_| CredentialError::InvalidTotp)?;
    let secret = TotpSecret::new(key, algorithm, digits);
    if !same_bytes(&encode(&secret)?, bytes) {
        return Err(CredentialError::InvalidTotp);
    }
    Ok(secret)
}

/// Whether `a` and `b` are equal, in time that depends only on their lengths.
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
