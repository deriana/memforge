//! Primitives of the file format, which is described in `docs/snapshot-format.md`.
//!
//! All numbers are little-endian. Files may be damaged or hostile, so no length
//! from a file is used for an allocation before it was checked.

use std::io::{ErrorKind, Read, Write};

use memforge_core::{Error, Result};
use sha2::{Digest, Sha256};

pub(crate) const MAGIC: &[u8; 8] = b"MFSNAP\r\n";

/// Most bytes in a chunk before compression.
pub(crate) const MAX_CHUNK: usize = 1 << 20;

/// Most bytes of metadata, enough for hundreds of thousands of regions.
pub(crate) const MAX_METADATA: usize = 64 << 20;

pub(crate) const TAG_END: u8 = 0;
pub(crate) const TAG_RAW: u8 = 1;
pub(crate) const TAG_LZ4: u8 = 2;

pub(crate) fn invalid(reason: impl Into<String>) -> Error {
    Error::InvalidFile(reason.into())
}

/// Passes everything on and hashes it on the way.
pub(crate) struct Hashing<T> {
    inner: T,
    hasher: Sha256,
}

impl<T> Hashing<T> {
    pub fn new(inner: T) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
        }
    }

    /// The hash of everything so far.
    pub fn hash(&self) -> [u8; 32] {
        self.hasher.clone().finalize().into()
    }

    /// Access that is not hashed.
    pub fn inner(&mut self) -> &mut T {
        &mut self.inner
    }
}

impl<W: Write> Hashing<W> {
    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.hasher.update(bytes);
        write_all(&mut self.inner, bytes)
    }
}

impl<R: Read> Hashing<R> {
    pub fn read(&mut self, buffer: &mut [u8]) -> Result<()> {
        read_exact(&mut self.inner, buffer)?;
        self.hasher.update(buffer);
        Ok(())
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut buffer = [0; N];
        self.read(&mut buffer)?;
        Ok(buffer)
    }

    /// Reads `len` bytes without trusting that the file has that many.
    pub fn bytes(&mut self, len: usize) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        (&mut self.inner)
            .take(len as u64)
            .read_to_end(&mut bytes)
            .map_err(|error| Error::os("read the snapshot", error))?;
        if bytes.len() != len {
            return Err(invalid("it ends too early"));
        }
        self.hasher.update(&bytes);
        Ok(bytes)
    }
}

pub(crate) fn write_all(out: &mut impl Write, bytes: &[u8]) -> Result<()> {
    out.write_all(bytes)
        .map_err(|error| Error::os("write the file", error))
}

pub(crate) fn read_exact(input: &mut impl Read, buffer: &mut [u8]) -> Result<()> {
    input.read_exact(buffer).map_err(|error| {
        if error.kind() == ErrorKind::UnexpectedEof {
            invalid("it ends too early")
        } else {
            Error::os("read the snapshot", error)
        }
    })
}

/// Reads fields from a block of metadata.
pub(crate) struct Fields<'a>(pub &'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let (field, rest) = self
            .0
            .split_at_checked(len)
            .ok_or_else(|| invalid("the metadata is incomplete"))?;
        self.0 = rest;
        Ok(field)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut bytes = [0; N];
        bytes.copy_from_slice(self.take(N)?);
        Ok(bytes)
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    pub fn string(&mut self) -> Result<String> {
        let len = usize::try_from(self.u32()?).map_err(|_| invalid("a text is too long"))?;
        String::from_utf8(self.take(len)?.to_vec())
            .map_err(|_| invalid("a text in the metadata is not valid UTF-8"))
    }

    pub fn optional<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<Option<T>> {
        match self.u8()? {
            0 => Ok(None),
            1 => read(self).map(Some),
            _ => Err(invalid("the metadata has an unknown marker")),
        }
    }
}

pub(crate) fn put_string(out: &mut Vec<u8>, text: &str) -> Result<()> {
    let len = u32::try_from(text.len())
        .map_err(|_| Error::LimitExceeded("a name in the metadata is too long".into()))?;
    out.extend(len.to_le_bytes());
    out.extend(text.as_bytes());
    Ok(())
}

pub(crate) fn put_optional<T>(
    out: &mut Vec<u8>,
    value: Option<T>,
    put: impl FnOnce(&mut Vec<u8>, T) -> Result<()>,
) -> Result<()> {
    out.push(u8::from(value.is_some()));
    value.map_or(Ok(()), |value| put(out, value))
}
