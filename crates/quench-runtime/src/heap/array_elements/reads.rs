//! Reading an array's values: element reads, slices, and the encoded views.

use super::*;

impl ArrayElements {
    /// A double backing's words, as doubles (holes are `Value::DELETED`'s NaN word); `None`
    /// for any other backing.
    #[inline]
    pub fn double_values(&self) -> Option<&[f64]> {
        // SAFETY: a double backing's first `len` words are initialized f64 bits.
        self.is_double().then(|| unsafe {
            std::slice::from_raw_parts(self.double_words().cast::<f64>(), self.len())
        })
    }

    /// Whether this array alone owns its double backing's words, so a store replaces them
    /// in place (a shared double backing copies before its store, `replace_in_place`).
    #[inline]
    pub(crate) fn owns_double_words(&self) -> bool {
        self.is_double() && self.header().owners == 1
    }

    /// A double backing's words that hold no hole (`ElementViews::Double`); `None` otherwise.
    #[inline]
    pub fn packed_double_values(&self) -> Option<&[f64]> {
        self.double_values().filter(|_| self.holds_no_hole())
    }

    /// The value at `index`, below the length.
    #[inline(always)]
    pub(super) fn read(&self, index: usize) -> Value {
        debug_assert!(index < self.len());
        // SAFETY: the first `len` values are initialized, in the backing's form.
        unsafe {
            if !self.is_encoded() {
                self.values().add(index).read()
            } else if self.is_narrow() {
                Value::from_narrow(self.narrow_values().add(index).read())
            } else if self.is_one_based() {
                decode_unboxed_double(self.double_words().add(index).read())
            } else {
                decode_double(self.double_words().add(index).read())
            }
        }
    }

    /// The value at `index`, or `None` past the length.
    #[inline(always)]
    pub fn get(&self, index: usize) -> Option<Value> {
        (index < self.len()).then(|| self.read(index))
    }

    #[inline]
    pub(crate) fn first(&self) -> Option<Value> {
        self.get(0)
    }

    /// The values in order.
    #[inline]
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = Value> + ExactSizeIterator + Clone + '_ {
        (0..self.len()).map(move |index| self.read(index))
    }

    /// The values of `range` in order.
    #[inline]
    pub fn range(
        &self,
        range: std::ops::Range<usize>,
    ) -> impl DoubleEndedIterator<Item = Value> + ExactSizeIterator + '_ {
        assert!(
            range.start <= range.end && range.end <= self.len(),
            "array range out of bounds"
        );
        range.map(move |index| self.read(index))
    }

    #[quench_macros::test_visible]
    pub(crate) fn to_vec(&self) -> Vec<Value> {
        self.iter().collect()
    }

    /// The values of a wide backing as a slice; `None` for a narrow one.
    #[inline(always)]
    pub fn wide_values(&self) -> Option<&[Value]> {
        // SAFETY: the first `len` values of a wide backing are initialized.
        (!self.is_encoded())
            .then(|| unsafe { std::slice::from_raw_parts(self.values(), self.len()) })
    }

    /// The packed words of a narrow backing (`Value::to_narrow`) as a slice; `None` for any
    /// other. A collection's trace reads them word by word: a heap test and a decode per
    /// element, with no per-element form dispatch (`read`).
    #[inline(always)]
    pub(crate) fn narrow_words(&self) -> Option<&[u32]> {
        // SAFETY: the first `len` words of a narrow backing are initialized.
        (self.is_encoded() && self.is_narrow())
            .then(|| unsafe { std::slice::from_raw_parts(self.narrow_values(), self.len()) })
    }

    /// `values_cow`.
    #[inline]
    pub fn as_slice(&self) -> std::borrow::Cow<'_, [Value]> {
        self.values_cow()
    }

    /// The values as a slice: borrowed from a wide backing, decoded from a narrow one.
    #[inline]
    pub fn values_cow(&self) -> std::borrow::Cow<'_, [Value]> {
        if self.is_encoded() {
            std::borrow::Cow::Owned(self.to_vec())
        } else {
            // SAFETY: the first `len` values of a wide backing are initialized.
            std::borrow::Cow::Borrowed(unsafe {
                std::slice::from_raw_parts(self.values(), self.len())
            })
        }
    }

    /// Whether every value is an int32 (so none is a hole, and none a heap reference).
    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn holds_only_int32(&self) -> bool {
        // A double backing's count is of holes (`DOUBLE_LEN`).
        self.header().others == 0 && !self.is_double()
    }

    /// Whether no value is a hole: the exact count of other values (holes included) is zero. `OTHERS_UNKNOWN`
    /// is never zero, so an unknown count answers no.
    #[inline(always)]
    pub(crate) fn holds_no_hole(&self) -> bool {
        self.header().others == 0
    }
}

/// Tests read wide backings as slices; the runtime reads through `get`, `iter` and
/// `values_cow`, which also read narrow ones.
#[cfg(any(test, feature = "test-support"))]
impl std::ops::Deref for ArrayElements {
    type Target = [Value];

    fn deref(&self) -> &[Value] {
        self.wide_values().expect("a test slices a wide backing")
    }
}

impl std::fmt::Debug for ArrayElements {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_list().entries(self.iter()).finish()
    }
}

impl PartialEq for ArrayElements {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}
