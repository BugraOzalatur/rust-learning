//! Wire protocol.
//!
//! Every message is a **frame**: a 4-byte big-endian length followed by that many bytes of
//! payload. TCP is a byte stream with no message boundaries; the length prefix restores them.
//!
//! Request payload: `op (1 byte) | key_len (2 bytes BE) | key | value`.
//! Response payload: `status (1 byte) | body`.

use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Largest accepted frame. Without a limit, a peer could announce a 4 GiB frame and make us
/// allocate it.
pub const MAX_FRAME: usize = 64 * 1024;

/// Protocol errors.
#[derive(Debug, Error)]
pub enum ProtoError {
    /// Announced frame larger than [`MAX_FRAME`].
    #[error("frame of {0} bytes exceeds the {MAX_FRAME}-byte limit")]
    TooLarge(usize),
    /// Payload doesn't decode.
    #[error("malformed message")]
    Malformed,
    /// Socket error (including the peer closing mid-frame).
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Reads one frame; `Ok(None)` on a clean EOF *between* frames.
///
/// Cancel safety: **not** cancel-safe (a partially read frame is lost if the future is
/// dropped). Callers only race it against shutdown, after which the connection is closed anyway.
///
/// # Errors
/// [`ProtoError`].
pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<Option<Vec<u8>>, ProtoError> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(ProtoError::TooLarge(len));
    }
    let mut buf = vec![0; len];
    r.read_exact(&mut buf).await?;
    Ok(Some(buf))
}

/// Writes one frame.
///
/// # Errors
/// [`ProtoError::TooLarge`] or I/O errors.
pub async fn write_frame<W: AsyncWrite + Unpin>(
    w: &mut W,
    payload: &[u8],
) -> Result<(), ProtoError> {
    let len = u32::try_from(payload.len())
        .ok()
        .filter(|&l| l as usize <= MAX_FRAME)
        .ok_or(ProtoError::TooLarge(payload.len()))?;
    w.write_all(&len.to_be_bytes()).await?;
    w.write_all(payload).await?;
    w.flush().await?;
    Ok(())
}

/// A request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Liveness check.
    Ping,
    /// Read a key.
    Get(Vec<u8>),
    /// Store a value.
    Set(Vec<u8>, Vec<u8>),
    /// Delete a key.
    Del(Vec<u8>),
}

/// A response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    /// Success, optionally with a value.
    Ok(Option<Vec<u8>>),
    /// Key not found.
    NotFound,
    /// Request rejected; message for the client.
    Error(String),
}

impl Request {
    /// Encodes the payload.
    ///
    /// # Errors
    /// [`ProtoError::Malformed`] if the key is longer than 65 535 bytes.
    pub fn encode(&self) -> Result<Vec<u8>, ProtoError> {
        let (op, key, value): (u8, &[u8], &[u8]) = match self {
            Self::Ping => (b'P', b"", b""),
            Self::Get(k) => (b'G', k, b""),
            Self::Set(k, v) => (b'S', k, v),
            Self::Del(k) => (b'D', k, b""),
        };
        let klen = u16::try_from(key.len()).map_err(|_| ProtoError::Malformed)?;
        let mut out = Vec::with_capacity(3 + key.len() + value.len());
        out.push(op);
        out.extend_from_slice(&klen.to_be_bytes());
        out.extend_from_slice(key);
        out.extend_from_slice(value);
        Ok(out)
    }

    /// Decodes a payload, validating every length.
    ///
    /// # Errors
    /// [`ProtoError::Malformed`].
    pub fn decode(p: &[u8]) -> Result<Self, ProtoError> {
        let [op, k1, k2, rest @ ..] = p else {
            return Err(ProtoError::Malformed);
        };
        let klen = usize::from(u16::from_be_bytes([*k1, *k2]));
        if rest.len() < klen {
            return Err(ProtoError::Malformed);
        }
        let (key, value) = rest.split_at(klen);
        match (op, key.is_empty(), value.is_empty()) {
            (b'P', true, true) => Ok(Self::Ping),
            (b'G', false, true) => Ok(Self::Get(key.to_vec())),
            (b'S', false, _) => Ok(Self::Set(key.to_vec(), value.to_vec())),
            (b'D', false, true) => Ok(Self::Del(key.to_vec())),
            _ => Err(ProtoError::Malformed),
        }
    }
}

impl Response {
    /// Encodes the payload.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Ok(None) => vec![b'+'],
            Self::Ok(Some(v)) => [b"=".as_slice(), v].concat(),
            Self::NotFound => vec![b'?'],
            Self::Error(m) => [b"!".as_slice(), m.as_bytes()].concat(),
        }
    }

    /// Decodes a payload.
    ///
    /// # Errors
    /// [`ProtoError::Malformed`].
    pub fn decode(p: &[u8]) -> Result<Self, ProtoError> {
        match p {
            [b'+'] => Ok(Self::Ok(None)),
            [b'=', v @ ..] => Ok(Self::Ok(Some(v.to_vec()))),
            [b'?'] => Ok(Self::NotFound),
            [b'!', m @ ..] => Ok(Self::Error(String::from_utf8_lossy(m).into_owned())),
            _ => Err(ProtoError::Malformed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for r in [
            Request::Ping,
            Request::Get(b"k".to_vec()),
            Request::Set(b"k".to_vec(), b"".to_vec()),
            Request::Set(b"k".to_vec(), b"v\0\xff".to_vec()),
            Request::Del(b"k".to_vec()),
        ] {
            assert_eq!(Request::decode(&r.encode().unwrap()).unwrap(), r);
        }
        for r in [
            Response::Ok(None),
            Response::Ok(Some(b"x".to_vec())),
            Response::NotFound,
            Response::Error("no".into()),
        ] {
            assert_eq!(Response::decode(&r.encode()).unwrap(), r);
        }
    }

    #[test]
    fn rejects_malformed() {
        for bad in [
            &b""[..],
            b"G",
            b"G\x00\x05abc",
            b"X\x00\x01k",
            b"G\x00\x00",
            b"P\x00\x01k",
        ] {
            assert!(Request::decode(bad).is_err(), "{bad:?}");
        }
    }

    #[tokio::test]
    async fn frame_limits() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        a.write_all(&u32::MAX.to_be_bytes()).await.unwrap();
        assert!(matches!(
            read_frame(&mut b).await,
            Err(ProtoError::TooLarge(_))
        ));
        assert!(matches!(
            write_frame(&mut a, &vec![0; MAX_FRAME + 1]).await,
            Err(ProtoError::TooLarge(_))
        ));
        drop(a);
        let (mut c, mut d) = tokio::io::duplex(1024);
        c.write_all(&[0, 0, 0, 10, 1, 2]).await.unwrap();
        drop(c);
        assert!(
            matches!(read_frame(&mut d).await, Err(ProtoError::Io(_))),
            "EOF mid-frame is an error"
        );
    }
}
