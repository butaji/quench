//! The typed reads of a snapshot's bytes: primitives, values, strings and record slices.

use super::*;

impl<'a> Reader<'a> {
    pub(crate) fn u8(&mut self) -> SnapshotResult<u8> {
        Ok(self.array::<1>()?[0])
    }

    #[inline]
    pub(crate) fn bool(&mut self) -> SnapshotResult<bool> {
        Ok(self.bools::<1>()?[0])
    }

    /// Read contiguous flags with one bounds check and one validity check.
    /// The wire representation remains one zero-or-one byte per flag.
    #[inline]
    pub(crate) fn bools<const N: usize>(&mut self) -> SnapshotResult<[bool; N]> {
        let bytes = self.array::<N>()?;
        if bytes.iter().fold(0, |bits, byte| bits | byte) > u8::from(true) {
            return Err(SnapshotError("invalid snapshot flag".into()));
        }
        Ok(bytes.map(|byte| byte != 0))
    }

    #[inline]
    pub(crate) fn u16(&mut self) -> SnapshotResult<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    #[inline]
    pub(crate) fn u32(&mut self) -> SnapshotResult<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    #[inline]
    pub(crate) fn u64(&mut self) -> SnapshotResult<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    pub(crate) fn i32(&mut self) -> SnapshotResult<i32> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    pub(crate) fn f64(&mut self) -> SnapshotResult<f64> {
        Ok(f64::from_bits(self.u64()?))
    }

    #[inline]
    pub(crate) fn len(&mut self) -> SnapshotResult<usize> {
        Ok(self.u32()? as usize)
    }

    #[inline]
    pub(crate) fn value(&mut self) -> SnapshotResult<crate::value::Value> {
        Ok(crate::value::Value::from_bits(self.u64()?))
    }

    pub(crate) fn values(&mut self) -> SnapshotResult<Vec<crate::value::Value>> {
        let words = self.words()?;
        if self.cursor - self.released < RELEASE_STRIDE {
            return Ok(words
                .iter()
                .map(|word| crate::value::Value::from_bits(u64::from_le_bytes(*word)))
                .collect());
        }
        Ok(self.values_releasing(words))
    }

    // Keep release handling out of the direct-copy path's instruction footprint.
    #[inline(never)]
    fn values_releasing(&mut self, words: &[[u8; size_of::<u64>()]]) -> Vec<crate::value::Value> {
        let mut values = Vec::with_capacity(words.len());
        let payload_start = self.cursor - size_of_val(words);
        // Preserve incremental reclamation for large mapped snapshots. Bounds
        // admission is still once for the whole span, not once per value.
        const VALUES_PER_RELEASE: usize = RELEASE_STRIDE / size_of::<u64>();
        for chunk in words.chunks(VALUES_PER_RELEASE) {
            values.extend(
                chunk
                    .iter()
                    .map(|word| crate::value::Value::from_bits(u64::from_le_bytes(*word))),
            );
            let copied_through = payload_start + values.len() * size_of::<u64>();
            if copied_through - self.released >= RELEASE_STRIDE {
                self.release_through(copied_through);
            }
        }
        values
    }

    pub(crate) fn option_value(&mut self) -> SnapshotResult<Option<crate::value::Value>> {
        Ok(if self.bool()? {
            Some(self.value()?)
        } else {
            None
        })
    }

    pub(crate) fn bytes(&mut self) -> SnapshotResult<&'a [u8]> {
        let len = self.len()?;
        self.take(len)
    }

    pub(crate) fn str(&mut self) -> SnapshotResult<&'a str> {
        std::str::from_utf8(self.bytes()?)
            .map_err(|_| SnapshotError("invalid snapshot text".into()))
    }

    pub(crate) fn string(&mut self) -> SnapshotResult<String> {
        self.str().map(str::to_owned)
    }

    pub(crate) fn option_string(&mut self) -> SnapshotResult<Option<String>> {
        Ok(if self.bool()? {
            Some(self.string()?)
        } else {
            None
        })
    }

    pub(crate) fn u16s(&mut self) -> SnapshotResult<Vec<u16>> {
        Ok(self
            .words()?
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect())
    }

    pub(crate) fn u32s(&mut self) -> SnapshotResult<Vec<u32>> {
        Ok(self.u32_iter()?.collect())
    }

    /// Admit the entire word span once, then decode directly from the snapshot.
    /// Borrow the reader until consumption so later reads cannot release these pages.
    /// Decoding requires no aligned loads.
    pub(crate) fn u32_iter(&mut self) -> SnapshotResult<impl ExactSizeIterator<Item = u32> + '_> {
        Ok(self.words()?.iter().copied().map(u32::from_le_bytes))
    }

    pub(crate) fn u64_iter(&mut self) -> SnapshotResult<impl ExactSizeIterator<Item = u64> + '_> {
        Ok(self.words()?.iter().copied().map(u64::from_le_bytes))
    }

    /// The fixed-width records `Writer::records` wrote.
    pub(crate) fn records<const WIDTH: usize>(&mut self) -> SnapshotResult<&'a [[u8; WIDTH]]> {
        self.words()
    }

    /// One checked byte span owns the bounds proof for every fixed-width element.
    /// Escaping iterators retain a reader borrow; owned decoders may release
    /// completed batches while the immutable input remains mapped.
    fn words<const WIDTH: usize>(&mut self) -> SnapshotResult<&'a [[u8; WIDTH]]> {
        let len = self.len()?;
        let bytes = self.take(
            len.checked_mul(WIDTH)
                .ok_or_else(|| SnapshotError("snapshot overflow".into()))?,
        )?;
        Ok(bytes.as_chunks::<WIDTH>().0)
    }
}
