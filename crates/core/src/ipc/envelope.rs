//! The XPC envelope (task 030.01, ADR 0012): each frame travels as an XPC dictionary with exactly
//! one key, [`DATA_KEY`], whose value is an XPC data object holding one whole frame as
//! [`encode`](super::encode) / [`encode_zeroizing`](super::encode_zeroizing) writes it (4-byte
//! big-endian length + JSON body).
//!
//! This module has no XPC type: the platform code reads the received object with libxpc's own
//! type, count and lookup calls into an [`EnvelopeView`], and [`open_envelope`] decides. The
//! allow-list is closed: a dictionary of exactly one key `data` of XPC data type, `1..=`
//! [`MAX_ENVELOPE_LEN`] bytes long. [`open_envelope`]'s checks run in this order, and the first
//! that fails names the refusal: not a dictionary → [`EnvelopeRefusal::NotDictionary`]; no `data`
//! → [`EnvelopeRefusal::DataMissing`]; a key count other than 1 → [`EnvelopeRefusal::ExtraKey`];
//! `data` not of data type → [`EnvelopeRefusal::DataNotData`]; 0 bytes →
//! [`EnvelopeRefusal::Empty`]; more than [`MAX_ENVELOPE_LEN`] → [`EnvelopeRefusal::Oversize`].
//! [`split_frame`] then checks the frame inside it.

use super::IpcError;
use super::frame::{FrameLen, HEADER_LEN, MAX_FRAME_LEN};

/// The one key of an envelope dictionary.
pub const DATA_KEY: &str = "data";

/// The largest `data` value accepted or sent: one frame of [`MAX_FRAME_LEN`] body bytes plus its
/// [`HEADER_LEN`]-byte length prefix (65 540 bytes).
pub const MAX_ENVELOPE_LEN: usize = HEADER_LEN + MAX_FRAME_LEN as usize;

/// What the platform code read from a received XPC object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvelopeView<'a> {
    /// The object is not an XPC dictionary.
    NotDictionary,
    /// An XPC dictionary.
    Dictionary {
        /// How many keys it holds.
        keys: usize,
        /// Its [`DATA_KEY`] value.
        data: DataView<'a>,
    },
}

/// The [`DATA_KEY`] value of a dictionary.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DataView<'a> {
    /// No such key.
    Missing,
    /// A value of another XPC type.
    NotData,
    /// An XPC data object's bytes.
    Bytes(&'a [u8]),
}

impl std::fmt::Debug for DataView<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => f.write_str("Missing"),
            Self::NotData => f.write_str("NotData"),
            Self::Bytes(b) => write!(f, "Bytes({} bytes)", b.len()),
        }
    }
}

/// Why an envelope was refused (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvelopeRefusal {
    /// Not an XPC dictionary.
    NotDictionary,
    /// No [`DATA_KEY`] key.
    DataMissing,
    /// A key besides [`DATA_KEY`].
    ExtraKey,
    /// [`DATA_KEY`] holds another XPC type.
    DataNotData,
    /// [`DATA_KEY`] holds 0 bytes.
    Empty,
    /// [`DATA_KEY`] holds more than [`MAX_ENVELOPE_LEN`] bytes.
    Oversize,
}

impl EnvelopeRefusal {
    /// Every variant, for tests.
    pub const ALL: [EnvelopeRefusal; 6] = [
        Self::NotDictionary,
        Self::DataMissing,
        Self::ExtraKey,
        Self::DataNotData,
        Self::Empty,
        Self::Oversize,
    ];

    /// The kind as logged.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::NotDictionary => "not_dictionary",
            Self::DataMissing => "data_missing",
            Self::ExtraKey => "extra_key",
            Self::DataNotData => "data_not_data",
            Self::Empty => "empty",
            Self::Oversize => "oversize",
        }
    }
}

/// The frame bytes of an envelope, by the module's closed list.
///
/// # Errors
/// The first [`EnvelopeRefusal`] of the module's order.
pub fn open_envelope(view: EnvelopeView<'_>) -> Result<&[u8], EnvelopeRefusal> {
    let EnvelopeView::Dictionary { keys, data } = view else {
        return Err(EnvelopeRefusal::NotDictionary);
    };
    let bytes = match data {
        DataView::Missing => return Err(EnvelopeRefusal::DataMissing),
        _ if keys != 1 => return Err(EnvelopeRefusal::ExtraKey),
        DataView::NotData => return Err(EnvelopeRefusal::DataNotData),
        DataView::Bytes(bytes) => bytes,
    };
    if bytes.is_empty() {
        Err(EnvelopeRefusal::Empty)
    } else if bytes.len() > MAX_ENVELOPE_LEN {
        Err(EnvelopeRefusal::Oversize)
    } else {
        Ok(bytes)
    }
}

/// The JSON body of one whole frame: fewer than 5 bytes, a zero length or a length other than
/// `frame.len() - 4` → [`IpcError::Malformed`]; a length above [`MAX_FRAME_LEN`] →
/// [`IpcError::FrameTooLarge`].
///
/// # Errors
/// The two refusals above.
pub fn split_frame(frame: &[u8]) -> Result<&[u8], IpcError> {
    if frame.len() <= HEADER_LEN {
        return Err(IpcError::Malformed);
    }
    let (header, body) = frame.split_at(HEADER_LEN);
    let mut h = [0u8; HEADER_LEN];
    h.copy_from_slice(header);
    let len = FrameLen::from_header(h)?;
    if len.get() == body.len() {
        Ok(body)
    } else {
        Err(IpcError::Malformed)
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use super::*;

    fn dict(keys: usize, data: DataView<'_>) -> EnvelopeView<'_> {
        EnvelopeView::Dictionary { keys, data }
    }

    /// T5: one row per refusal, in the module's order, plus a test-defined view (7 keys and no
    /// `data`) that the default order refuses as `DataMissing`.
    #[test]
    fn envelope_refusals_table() {
        let big = vec![1u8; MAX_ENVELOPE_LEN + 1];
        let rows: [(EnvelopeView<'_>, EnvelopeRefusal); 8] = [
            (EnvelopeView::NotDictionary, EnvelopeRefusal::NotDictionary),
            (dict(0, DataView::Missing), EnvelopeRefusal::DataMissing),
            (dict(7, DataView::Missing), EnvelopeRefusal::DataMissing),
            (dict(2, DataView::Bytes(b"x")), EnvelopeRefusal::ExtraKey),
            (dict(2, DataView::NotData), EnvelopeRefusal::ExtraKey),
            (dict(1, DataView::NotData), EnvelopeRefusal::DataNotData),
            (dict(1, DataView::Bytes(b"")), EnvelopeRefusal::Empty),
            (dict(1, DataView::Bytes(&big)), EnvelopeRefusal::Oversize),
        ];
        for (view, want) in rows {
            assert_eq!(open_envelope(view), Err(want), "{view:?}");
        }
        let kinds: Vec<&str> = EnvelopeRefusal::ALL.iter().map(|r| r.kind()).collect();
        assert_eq!(
            kinds,
            [
                "not_dictionary",
                "data_missing",
                "extra_key",
                "data_not_data",
                "empty",
                "oversize"
            ]
        );
    }

    /// T6: 0, 1, the limit and one byte over.
    #[test]
    fn size_boundaries() {
        assert_eq!(MAX_ENVELOPE_LEN, 65_540);
        let at = vec![0u8; MAX_ENVELOPE_LEN];
        assert_eq!(
            open_envelope(dict(1, DataView::Bytes(&at))).unwrap().len(),
            65_540
        );
        let over = vec![0u8; MAX_ENVELOPE_LEN + 1];
        assert_eq!(
            open_envelope(dict(1, DataView::Bytes(&over))),
            Err(EnvelopeRefusal::Oversize)
        );
        assert_eq!(open_envelope(dict(1, DataView::Bytes(b"x"))), Ok(&b"x"[..]));
        assert_eq!(split_frame(b"x"), Err(IpcError::Malformed));
        assert_eq!(
            open_envelope(dict(1, DataView::Bytes(b""))),
            Err(EnvelopeRefusal::Empty)
        );
    }

    /// T8b: the frame split's closed table.
    #[test]
    fn split_frame_table() {
        let frame = super::super::encode(&"ab").unwrap();
        assert_eq!(split_frame(&frame), Ok(&b"\"ab\""[..]));
        let rows: [(Vec<u8>, IpcError); 7] = [
            (vec![], IpcError::Malformed),
            (vec![0, 0, 0, 1], IpcError::Malformed),
            (vec![0, 0, 0, 0, b'x'], IpcError::Malformed),
            (vec![0, 0, 0, 2, b'x'], IpcError::Malformed),
            (vec![0, 0, 0, 1, b'x', b'y'], IpcError::Malformed),
            (
                [&(MAX_FRAME_LEN + 1).to_be_bytes()[..], b"x"].concat(),
                IpcError::FrameTooLarge,
            ),
            (
                [&u32::MAX.to_be_bytes()[..], b"x"].concat(),
                IpcError::FrameTooLarge,
            ),
        ];
        for (bytes, want) in rows {
            assert_eq!(split_frame(&bytes), Err(want), "{bytes:?}");
        }
        let max = vec![b'x'; MAX_FRAME_LEN as usize];
        let whole = [&MAX_FRAME_LEN.to_be_bytes()[..], &max].concat();
        assert_eq!(split_frame(&whole).unwrap().len(), 65_536);
    }

    #[test]
    fn data_view_debug_prints_no_bytes() {
        let text = format!("{:?}", DataView::Bytes(b"PLANTED-SECRET-7f3a"));
        assert_eq!(text, "Bytes(19 bytes)");
    }
}
