//! Length-prefixed frames: a 4-byte big-endian length, then that many bytes of JSON.

use std::io;

use secrecy::zeroize::Zeroizing;
use serde::Serialize;

use super::IpcError;

/// The largest frame body accepted or sent, in bytes (64 KiB).
pub const MAX_FRAME_LEN: u32 = 64 * 1024;

/// Size of the length prefix, in bytes.
pub const HEADER_LEN: usize = 4;

/// A frame body length in `1..=MAX_FRAME_LEN`. It is only built by [`FrameLen::from_header`], and
/// the body buffer is only allocated through [`FrameLen::buffer`], so a claimed length above the
/// maximum is never allocated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameLen(u32);

impl FrameLen {
    /// Parses a length prefix: `0` is [`IpcError::Malformed`], above [`MAX_FRAME_LEN`] is
    /// [`IpcError::FrameTooLarge`].
    ///
    /// # Errors
    /// The two refusals above.
    pub fn from_header(header: [u8; HEADER_LEN]) -> Result<Self, IpcError> {
        match u32::from_be_bytes(header) {
            0 => Err(IpcError::Malformed),
            n if n > MAX_FRAME_LEN => Err(IpcError::FrameTooLarge),
            n => Ok(FrameLen(n)),
        }
    }

    /// The body length in bytes.
    #[must_use]
    pub fn get(self) -> usize {
        // A u32 at most MAX_FRAME_LEN fits every usize this crate builds for (32 and 64 bit).
        self.0 as usize
    }

    /// A zeroed buffer of exactly this length, to read the body into.
    #[must_use]
    pub fn buffer(self) -> Vec<u8> {
        vec![0; self.get()]
    }
}

/// Encodes `msg` as one frame (length prefix + JSON body).
///
/// # Errors
/// [`IpcError::FrameTooLarge`] when the body is above [`MAX_FRAME_LEN`]; [`IpcError::Malformed`]
/// when the value can't be serialized.
pub fn encode<T: Serialize>(msg: &T) -> Result<Vec<u8>, IpcError> {
    let body = serde_json::to_vec(msg).map_err(|_| IpcError::Malformed)?;
    let len = u32::try_from(body.len()).map_err(|_| IpcError::FrameTooLarge)?;
    if len > MAX_FRAME_LEN {
        return Err(IpcError::FrameTooLarge);
    }
    let mut out = Vec::with_capacity(HEADER_LEN + body.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// A writer into a `Vec` that never grows it: a write past its capacity fails.
pub(crate) struct NoGrow<'a>(pub(crate) &'a mut Vec<u8>);

impl io::Write for NoGrow<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.0.len() + buf.len() > self.0.capacity() {
            return Err(io::Error::other("frame body over the maximum"));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// [`encode`] into one buffer that is zeroized when dropped (task 008: frames that carry a
/// Session cookie or a password). The buffer is allocated once with room for the largest frame
/// and never grows, so no reallocation leaves a copy of the body behind.
///
/// # Errors
/// As [`encode`].
pub fn encode_zeroizing<T: Serialize>(msg: &T) -> Result<Zeroizing<Vec<u8>>, IpcError> {
    let max = HEADER_LEN + FrameLen(MAX_FRAME_LEN).get();
    let mut out = Zeroizing::new(Vec::with_capacity(max));
    out.extend_from_slice(&[0; HEADER_LEN]);
    serde_json::to_writer(NoGrow(&mut out), msg).map_err(|e| {
        if e.is_io() {
            IpcError::FrameTooLarge
        } else {
            IpcError::Malformed
        }
    })?;
    let len = u32::try_from(out.len() - HEADER_LEN).map_err(|_| IpcError::FrameTooLarge)?;
    out[..HEADER_LEN].copy_from_slice(&len.to_be_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_prefix_boundaries() {
        let cases: [(u32, Result<usize, IpcError>); 6] = [
            (0, Err(IpcError::Malformed)),
            (1, Ok(1)),
            (MAX_FRAME_LEN - 1, Ok(65_535)),
            (MAX_FRAME_LEN, Ok(65_536)),
            (MAX_FRAME_LEN + 1, Err(IpcError::FrameTooLarge)),
            (u32::MAX, Err(IpcError::FrameTooLarge)),
        ];
        for (len, want) in cases {
            assert_eq!(
                FrameLen::from_header(len.to_be_bytes()).map(FrameLen::get),
                want,
                "length {len}"
            );
        }
    }

    #[test]
    fn buffer_has_exactly_the_frame_length() {
        let len = FrameLen::from_header(7u32.to_be_bytes()).unwrap();
        assert_eq!(len.buffer().len(), 7);
    }

    #[test]
    fn encode_writes_big_endian_length_then_json() {
        let frame = encode(&"ab").unwrap();
        assert_eq!(frame, [0, 0, 0, 4, b'"', b'a', b'b', b'"']);
    }

    #[test]
    fn encode_refuses_a_body_over_the_maximum() {
        // The JSON string adds two quote bytes, so MAX - 2 characters is exactly MAX bytes.
        let max = usize::try_from(MAX_FRAME_LEN).unwrap();
        assert!(encode(&"x".repeat(max - 2)).is_ok());
        assert_eq!(encode(&"x".repeat(max - 1)), Err(IpcError::FrameTooLarge));
    }

    /// T33: same bytes as `encode`, one allocation that never grows, the same maximum.
    #[test]
    fn encode_zeroizing_matches_encode_and_never_grows() {
        let max = usize::try_from(MAX_FRAME_LEN).unwrap();
        for value in ["ab".to_owned(), "x".repeat(max - 2), "é\\\"".to_owned()] {
            let z = encode_zeroizing(&value).unwrap();
            assert_eq!(&z[..], &encode(&value).unwrap()[..]);
            assert_eq!(z.capacity(), HEADER_LEN + max);
        }
        assert_eq!(
            encode_zeroizing(&"x".repeat(max - 1)),
            Err(IpcError::FrameTooLarge)
        );
        let reply = crate::ipc::Reply::CookieIssued {
            profile_id: crate::profile::ProfileId::parse(crate::ipc::test_fixtures::ID).unwrap(),
            cookie: crate::credentials::SessionCookie::from_bytes(b"c").unwrap(),
        };
        assert_eq!(
            &encode_zeroizing(&reply).unwrap()[..],
            &encode(&reply).unwrap()[..]
        );
    }
}
