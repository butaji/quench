//! Reading an array's values: element reads, slices, and the encoded views.

use super::*;

impl ArrayElements {
    /// A double backing's words, as doubles (holes are `Value::DELETED`'s NaN word); `None`
    /// for any other backing.
    #[inline]
    pub fn double_values<'a>(&self, arena: &'a impl RunRead<HeaderView>) -> Option<&'a [f64]> {
        // SAFETY: a double backing's first `len` words are initialized f64 bits.
        self.is_double(arena).then(|| unsafe {
            std::slice::from_raw_parts(self.double_ptr(arena).cast::<f64>(), self.len(arena))
        })
    }

    /// Whether this array alone owns its double backing's words, so a store replaces them
    /// in place (a shared double backing copies before its store, `replace_in_place`).
    #[inline]
    pub(crate) fn owns_double_words(&self, arena: &impl RunRead<HeaderView>) -> bool {
        self.is_double(arena) && self.owner_count(arena) == 1
    }

    /// A double backing's words that hold no hole (`ElementViews::Double`); `None` otherwise.
    #[inline]
    pub fn packed_double_values<'a>(&self, arena: &'a impl RunRead<HeaderView>) -> Option<&'a [f64]> {
        self.double_values(arena).filter(|_| self.holds_no_hole(arena))
    }

    /// The value at `index`, below the length.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn read(&self, arena: &impl RunRead<HeaderView>, index: usize) -> Value {
        let view = self.view(arena);
        debug_assert!(index < view.len());
        let bytes = self.bytes(arena).as_ptr();
        // SAFETY: the first `len` values are initialized, in the run's form, and within its bytes.
        unsafe {
            match view.encoding() {
                Encoding::Wide => bytes.cast::<Value>().add(index).read(),
                Encoding::Narrow => Value::from_narrow(bytes.cast::<u32>().add(index).read()),
                Encoding::Double if view.origin() == Origin::One => {
                    decode_unboxed_double(bytes.cast::<u64>().add(index).read())
                }
                Encoding::Double => decode_double(bytes.cast::<u64>().add(index).read()),
            }
        }
    }

    /// The value at `index`, or `None` past the length.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn get(&self, arena: &impl RunRead<HeaderView>, index: usize) -> Option<Value> {
        (index < self.len(arena)).then(|| self.read(arena, index))
    }

    #[inline]
    pub(crate) fn first(&self, arena: &impl RunRead<HeaderView>) -> Option<Value> {
        self.get(arena, 0)
    }

    /// The values in order.
    #[inline]
    pub fn iter<'a>(
        &'a self,
        arena: &'a impl RunRead<HeaderView>,
    ) -> impl DoubleEndedIterator<Item = Value> + ExactSizeIterator + Clone + 'a {
        (0..self.len(arena)).map(move |index| self.read(arena, index))
    }

    /// The values of `range` in order.
    #[inline]
    pub fn range<'a>(
        &'a self,
        arena: &'a impl RunRead<HeaderView>,
        range: std::ops::Range<usize>,
    ) -> impl DoubleEndedIterator<Item = Value> + ExactSizeIterator + 'a {
        assert!(
            range.start <= range.end && range.end <= self.len(arena),
            "array range out of bounds"
        );
        range.map(move |index| self.read(arena, index))
    }

    #[quench_macros::test_visible]
    pub(crate) fn to_vec(&self, arena: &impl RunRead<HeaderView>) -> Vec<Value> {
        self.iter(arena).collect()
    }

    /// The values of a wide backing as a slice; `None` for an encoded one.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn wide_values<'a>(&self, arena: &'a impl RunRead<HeaderView>) -> Option<&'a [Value]> {
        // SAFETY: the first `len` values of a wide backing are initialized.
        (!self.is_encoded(arena))
            .then(|| unsafe { std::slice::from_raw_parts(self.wide_ptr(arena), self.len(arena)) })
    }

    /// The packed words of a narrow backing (`Value::to_narrow`) as a slice; `None` for any
    /// other. A collection's trace reads them word by word (`read` decodes one at a time).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn narrow_words<'a>(&self, arena: &'a impl RunRead<HeaderView>) -> Option<&'a [u32]> {
        // SAFETY: the first `len` words of a narrow backing are initialized.
        self.is_narrow(arena).then(|| unsafe {
            std::slice::from_raw_parts(self.narrow_ptr(arena), self.len(arena))
        })
    }

    /// The values as a slice: borrowed from a wide backing, decoded from an encoded one.
    #[inline]
    pub fn values_cow<'a>(&self, arena: &'a impl RunRead<HeaderView>) -> std::borrow::Cow<'a, [Value]> {
        match self.wide_values(arena) {
            Some(values) => std::borrow::Cow::Borrowed(values),
            None => std::borrow::Cow::Owned(self.to_vec(arena)),
        }
    }

    /// Whether every value is an int32 (so none is a hole, and none a heap reference).
    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn holds_only_int32(&self, arena: &impl RunRead<HeaderView>) -> bool {
        // A double backing's count is of holes (`DOUBLE_LEN`).
        self.others_count(arena) == 0 && !self.is_double(arena)
    }

    /// Whether no value is a hole: the exact count of other values (holes included) is zero.
    /// `OTHERS_UNKNOWN` is never zero, so an unknown count answers no.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn holds_no_hole(&self, arena: &impl RunRead<HeaderView>) -> bool {
        self.others_count(arena) == 0
    }
}
