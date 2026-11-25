//! Length-prefixed frames: a 4-byte big-endian length, then that many bytes of JSON.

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
}
