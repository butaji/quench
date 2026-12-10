//! Constructing a backing: from values, from parts, from a generator, or as a young run.

use super::*;

impl ArrayElements {
    /// No values, in the shared empty header.
    #[inline(always)]
    pub(crate) fn new() -> Self {
        Self {
            header: NonNull::from(&EMPTY),
        }
    }

    /// No values, in the shared empty 1-based header.
    #[inline]
    pub(crate) fn new_one_based() -> Self {
        Self {
            header: NonNull::from(&EMPTY_ONE_BASED),
        }
    }

    pub(crate) fn holes_one_based(len: usize) -> Self {
        if len == 0 {
            return Self::new_one_based();
        }
        let elements = Self::filled(len, Value::DELETED);
        // SAFETY: fresh allocation owned alone.
        unsafe { (*elements.header.as_ptr()).head.len |= ORIGIN_ONE_LEN };
        elements
    }

    pub(crate) fn from_fn_one_based(len: usize, value: impl FnMut(usize) -> Value) -> Self {
        if len == 0 {
            return Self::new_one_based();
        }
        let elements = Self::from_fn(len, value);
        // SAFETY: fresh allocation owned alone.
        unsafe { (*elements.header.as_ptr()).head.len |= ORIGIN_ONE_LEN };
        elements
    }

    #[inline]
    pub(crate) fn from_slice(values: &[Value]) -> Self {
        if values.is_empty() {
            return Self::new();
        }
        Self::copied(values, others(values))
    }

    /// A backing of `values`, `others` of which are not int32s.
    #[inline]
    pub(super) fn copied(values: &[Value], others: u32) -> Self {
        let elements = Self::allocate(values.len(), values.len());
        // SAFETY: the new allocation holds `values.len()` slots after the header.
        unsafe {
            std::ptr::copy_nonoverlapping(values.as_ptr(), elements.values(), values.len());
            (*elements.header.as_ptr()).head.others = others;
        }
        elements
    }

    /// A backing of the values of `parts`, in order, copied into one allocation of their total
    /// length, their count of other values taken by `others`'s rule, holes included.
    pub(crate) fn from_parts(parts: &[&[Value]]) -> Self {
        let len = parts_len(parts);
        if len == 0 {
            return Self::new();
        }
        let elements = Self::allocate(len, len);
        // SAFETY: the new allocation holds `len` slots after the header, and no part aliases it.
        let counted = unsafe { write_parts(elements.values(), parts) };
        // SAFETY: the allocation is fresh and this array alone owns it.
        unsafe { (*elements.header.as_ptr()).head.others = counted };
        elements
    }

    /// The `len` values `value` gives for each index in order, written straight into a
    /// backing allocated at its final size, with no intermediate buffer.
    pub(crate) fn from_fn(len: usize, mut value: impl FnMut(usize) -> Value) -> Self {
        if len == 0 {
            return Self::new();
        }
        let mut elements = Self::allocate(len, len);
        let mut counted = 0;
        for slot in 0..len {
            let written = value(slot);
            counted += other(written);
            // SAFETY: the new allocation holds `len` slots after the header.
            unsafe { elements.values().add(slot).write(written) };
        }
        elements.make_mut().set_others(counted);
        elements
    }

    /// `from_fn` of a constant: `len` copies of `value` in one allocation, filled as a slice,
    /// whose count of others is `len` when `value` is no int32 and none otherwise.
    pub(crate) fn filled(len: usize, value: Value) -> Self {
        if len == 0 {
            return Self::new();
        }
        let mut elements = Self::allocate(len, len);
        // SAFETY: the new allocation holds `len` slots after the header.
        unsafe { std::slice::from_raw_parts_mut(elements.values(), len) }.fill(value);
        let counted = if other(value) == 0 { 0 } else { len as u32 };
        elements.make_mut().set_others(counted);
        elements
    }

    /// The young run (`HEADER_VALUES` and then `len` values) at `run` for the `len` values
    /// `value` gives for each index in order, admitting reads until a write or a survived
    /// collection copies it to an allocation (`make_mut`, `leave_nursery`).
    ///
    /// # Safety
    /// `run` starts `HEADER_VALUES + len` values of the arena's nursery that nothing else
    /// holds, and the array record that takes these elements is made before any collection.
    pub(crate) unsafe fn young(
        run: NonNull<Value>,
        len: usize,
        mut value: impl FnMut(usize) -> Value,
    ) -> Self {
        debug_assert!(len > 0);
        let header = run.cast::<Header>();
        let elements = Self { header };
        // The header is written last, so the values are addressed past it, not through it
        // (`values` reads the header's form).
        // SAFETY: the run starts with room for a header and holds `len` values after it.
        let values = unsafe { run.as_ptr().cast::<u8>().add(VALUES_OFFSET).cast::<Value>() };
        let mut counted = 0;
        for slot in 0..len {
            let written = value(slot);
            counted += other(written);
            // SAFETY: the run holds `len` values after the header.
            unsafe { values.add(slot).write(written) };
        }
        // SAFETY: the run starts with room for a header, which no owner counts.
        unsafe {
            header.as_ptr().write(Header {
                head: ArrayHeaderHead {
                    owners: 0,
                    len: len as u32,
                    capacity: len as u32,
                    others: counted,
                },
            });
        }
        elements
    }

    /// The young run at `run` for the values of `parts`, in order, as `from_parts` gives them:
    /// admitting reads until a write or a survived collection copies it (`make_mut`,
    /// `leave_nursery`).
    ///
    /// # Safety
    /// As for `young`: `run` starts `HEADER_VALUES + len` values that nothing else holds, where
    /// `len` is the parts' total, and the array record that takes these elements is made before
    /// any collection.
    pub(crate) unsafe fn young_from_parts(run: NonNull<Value>, parts: &[&[Value]]) -> Self {
        let len = parts_len(parts);
        debug_assert!(len > 0);
        let header = run.cast::<Header>();
        // SAFETY: the run starts with room for a header and holds `len` values after it.
        let values = unsafe { run.as_ptr().cast::<u8>().add(VALUES_OFFSET).cast::<Value>() };
        // SAFETY: the run holds `len` values after the header, and no part aliases it.
        let counted = unsafe { write_parts(values, parts) };
        // SAFETY: the run starts with room for a header, which no owner counts.
        unsafe {
            header.as_ptr().write(Header {
                head: ArrayHeaderHead {
                    owners: 0,
                    len: len as u32,
                    capacity: len as u32,
                    others: counted,
                },
            });
        }
        Self { header }
    }
}

impl Default for ArrayElements {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> From<[Value; N]> for ArrayElements {
    fn from(values: [Value; N]) -> Self {
        Self::from_slice(&values)
    }
}

impl From<Vec<Value>> for ArrayElements {
    fn from(values: Vec<Value>) -> Self {
        Self::from_slice(&values)
    }
}
