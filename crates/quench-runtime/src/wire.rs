//! The wire codec: the fixed-width little-endian primitives, counted runs and failures that
//! snapshots and bytecode residuals both write and read. Each format keeps the framing around
//! them (its header, LEB128 packing, atom ids, release hooks) and the wording of its failures,
//! which its `From<WireError>` conversion gives it.

/// A primitive that could not be read or written. Each format words it in its own error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireError {
    /// The input ends before the value does.
    Truncated,
    /// A length or count whose byte size is out of range.
    Overflow,
    /// A boolean byte that is neither zero nor one.
    InvalidBool,
    /// Text whose bytes are not UTF-8.
    InvalidText,
    /// Bytes remain after the last value.
    Trailing,
}

impl WireError {
    /// Snapshot and residual error wordings, one row per failure kind.
    const fn messages(self) -> (&'static str, &'static str) {
        match self {
            Self::Truncated => ("truncated snapshot", "truncated residual"),
            Self::Overflow => ("snapshot overflow", "residual overflow"),
            Self::InvalidBool => ("invalid snapshot flag", "invalid residual boolean"),
            Self::InvalidText => ("invalid snapshot text", "invalid residual string"),
            Self::Trailing => ("trailing snapshot bytes", "trailing residual data"),
        }
    }

    pub(crate) const fn snapshot_message(self) -> &'static str {
        self.messages().0
    }

    pub(crate) const fn residual_message(self) -> &'static str {
        self.messages().1
    }
}

impl From<WireError> for String {
    fn from(error: WireError) -> Self {
        error.residual_message().into()
    }
}

/// The bytes of one encoding as they are written.
pub struct WireWriter {
    pub(crate) bytes: Vec<u8>,
}

impl WireWriter {
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(capacity),
        }
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    pub fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    pub fn u16(&mut self, value: u16) {
        self.raw(&value.to_le_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.raw(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.raw(&value.to_le_bytes());
    }

    pub fn i32(&mut self, value: i32) {
        self.raw(&value.to_le_bytes());
    }

    /// A length or count, which an encoding keeps below `u32::MAX`.
    pub fn len(&mut self, value: usize) {
        self.u32(u32::try_from(value).expect("wire lengths fit u32"));
    }

    /// Length-prefixed bytes.
    pub fn bytes(&mut self, bytes: &[u8]) {
        self.len(bytes.len());
        self.raw(bytes);
    }

    pub fn str(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    pub fn u16s(&mut self, units: &[u16]) {
        self.len(units.len());
        for unit in units {
            self.u16(*unit);
        }
    }

    pub fn u32s(&mut self, values: &[u32]) {
        self.len(values.len());
        for value in values {
            self.u32(*value);
        }
    }

    pub fn u64s(&mut self, values: &[u64]) {
        self.len(values.len());
        for value in values {
            self.u64(*value);
        }
    }

    /// Fixed-width records, counted and written back to back.
    pub fn records<const WIDTH: usize>(
        &mut self,
        records: impl ExactSizeIterator<Item = [u8; WIDTH]>,
    ) {
        self.len(records.len());
        for record in records {
            self.raw(&record);
        }
    }
}

impl Default for WireWriter {
    fn default() -> Self {
        Self::new()
    }
}

/// The input of one encoding, read in order from `at`.
pub struct WireReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> WireReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// The offset of the next unread byte.
    pub fn position(&self) -> usize {
        self.at
    }

    /// Moves the next read to `at`, for a format that decodes past the cursor itself.
    pub fn seek(&mut self, at: usize) {
        self.at = at;
    }

    /// The whole input, from its start.
    pub fn input(&self) -> &'a [u8] {
        self.bytes
    }

    /// The input between two offsets, which a reader has already read past.
    pub fn span(&self, range: std::ops::Range<usize>) -> &'a [u8] {
        &self.bytes[range]
    }

    /// The bytes not read yet.
    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }

    pub fn finish(self) -> Result<(), WireError> {
        if self.at == self.bytes.len() {
            Ok(())
        } else {
            Err(WireError::Trailing)
        }
    }

    pub fn take(&mut self, len: usize) -> Result<&'a [u8], WireError> {
        let end = self.at.checked_add(len).ok_or(WireError::Overflow)?;
        let bytes = self.bytes.get(self.at..end).ok_or(WireError::Truncated)?;
        self.at = end;
        Ok(bytes)
    }

    /// The next `N` bytes, read without a call when they are all present.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], WireError> {
        match self.bytes.get(self.at..).and_then(<[u8]>::first_chunk::<N>) {
            Some(bytes) => {
                self.at += N;
                Ok(*bytes)
            }
            None => Ok(self.take(N)?.try_into().expect("take returns N bytes")),
        }
    }

    pub fn u8(&mut self) -> Result<u8, WireError> {
        Ok(self.array::<1>()?[0])
    }

    pub fn bool(&mut self) -> Result<bool, WireError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(WireError::InvalidBool),
        }
    }

    pub fn u16(&mut self) -> Result<u16, WireError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32, WireError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Result<u64, WireError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    pub fn i32(&mut self) -> Result<i32, WireError> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    pub fn len(&mut self) -> Result<usize, WireError> {
        Ok(self.u32()? as usize)
    }

    pub fn is_empty(&mut self) -> Result<bool, WireError> {
        Ok(self.len()? == 0)
    }

    /// The `width`-byte records of a run of `len` items, borrowed from the input.
    pub fn run<const WIDTH: usize>(
        &mut self,
        len: usize,
    ) -> Result<&'a [[u8; WIDTH]], WireError> {
        let bytes = self.take(len.checked_mul(WIDTH).ok_or(WireError::Overflow)?)?;
        Ok(bytes.as_chunks::<WIDTH>().0)
    }

    /// A run of `len` items, each decoded from its `WIDTH` bytes by `decode`.
    pub fn decode_run<const WIDTH: usize, T>(
        &mut self,
        len: usize,
        decode: fn([u8; WIDTH]) -> T,
    ) -> Result<Vec<T>, WireError> {
        Ok(self.run::<WIDTH>(len)?.iter().copied().map(decode).collect())
    }

    pub fn u16s(&mut self) -> Result<Vec<u16>, WireError> {
        let len = self.len()?;
        self.decode_run(len, u16::from_le_bytes)
    }
}

/// `bytes` as text.
pub fn text(bytes: &[u8]) -> Result<&str, WireError> {
    std::str::from_utf8(bytes).map_err(|_| WireError::InvalidText)
}
