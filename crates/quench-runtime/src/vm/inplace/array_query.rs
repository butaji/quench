//! In-place fast paths for `Array.prototype.at`, `lastIndexOf`, `reverse`, `toReversed` and
//! `with`: each completes the call with no guest code and no raised error, or answers `None`
//! so the general native runs.
use super::super::array_view::{Match, Search};
use super::super::*;

/// The `indexOf`-style result for "not found".
const NOT_FOUND: i32 = -1;

/// Inline capacity of the staging buffer a copied element list is built in.
const INLINE_VALUES: usize = 16;

impl Vm {
    /// `Array.prototype.at(index)` on a dense array with an int32 `index`. A negative index counts
    /// from the end. A present element is returned; a hole, or an index past either end, is `None`
    /// except past the end of an array of `Array.prototype` whose chain holds no index, which reads
    /// `undefined`.
    pub fn plain_array_at(&mut self, receiver: Value, args: &[Value]) -> Option<Value> {
        let index = args.first()?.as_int()?;
        let length = self.array_search_elements(receiver)?.len(self.heap.element_arena());
        let Some(position) = at_position(index, length) else {
            return self.undefined_past_end(receiver);
        };
        let value = self.array_search_elements(receiver)?.get(self.heap.element_arena(), position)?;
        (!value.is_deleted()).then_some(value)
    }

    /// The `undefined` a read past the end of `receiver` gives when `receiver` is an array of this
    /// realm's `Array.prototype` and no prototype on that chain holds an index; `None` otherwise.
    fn undefined_past_end(&self, receiver: Value) -> Option<Value> {
        let of_array_proto = self.heap.array(receiver)?.proto() == self.proto.array;
        (of_array_proto && self.chain_holds_no_index(self.proto.array)).then_some(Value::UNDEFINED)
    }

    /// `Array.prototype.lastIndexOf(searchElement, fromIndex)` over a dense array, searched with
    /// strict equality as `indexOf` is. The start is the last index when `fromIndex` is absent,
    /// else an int32 as the spec clamps it. A hole the search reaches is left to the general
    /// algorithm (`None`).
    pub fn plain_array_last_index_of(&mut self, receiver: Value, args: &[Value]) -> Option<Value> {
        let search = args.first().copied().unwrap_or(Value::UNDEFINED);
        let length = self.array_search_elements(receiver)?.len(self.heap.element_arena());
        let Ok(start) = usize::try_from(last_index_start(args.get(1).copied(), length)?) else {
            return Some(Value::integer(NOT_FOUND));
        };
        match self.search_dense(receiver, 0..start + 1, true, search, Match::Strict) {
            Search::Found(index) => Some(Value::length(index)),
            Search::Missing => Some(Value::integer(NOT_FOUND)),
            Search::Resume(_) => None,
        }
    }

    /// `Array.prototype.reverse()` in place: an array whose elements are ordinary and all present
    /// (`holds_ordinary_elements`, which also excludes indexed, length and sparse descriptors, and
    /// no hole). Every HasProperty, Get and Set reads or writes an own data element and observes
    /// nothing, so the backing is reversed and the receiver returned. Moving values within one
    /// array stores no new reference. The array is looked up once.
    pub fn plain_array_reverse(&mut self, receiver: Value, _args: &[Value]) -> Option<Value> {
        let array = self.heap.array_store_mut(receiver, Value::UNDEFINED)?;
        if !array.holds_ordinary_elements(self.heap.extras_arena()) {
            return None;
        }
        super::super::index::mutable_array_elements(array.elements_mut(self.heap.extras_arena(), self.heap.element_arena(), self.heap.extras_arena(), self.heap.element_arena()))
            .reverse_unless_holed(self.heap.element_arena())
            .then_some(receiver)
    }

    /// `Array.prototype.toReversed()` of a dense array with no hole: a new array of its elements in
    /// reverse order, copied from the backing as `array_of` copies a slice.
    pub fn plain_array_to_reversed(&mut self, receiver: Value, _args: &[Value]) -> Option<Value> {
        let elements = self.array_search_elements(receiver)?;
        if elements.iter(self.heap.element_arena()).any(|value| value.is_deleted()) {
            return None;
        }
        let mut values = smallvec::SmallVec::<[Value; INLINE_VALUES]>::new();
        values.extend(elements.iter(self.heap.element_arena()).rev());
        Some(self.array_of(&values))
    }

    /// `Array.prototype.with(index, value)` of a dense array with no hole and an int32 `index` in
    /// range: a new array of the elements with `value` at the relative index. An index past either
    /// end, which throws, is `None` for the general native.
    pub fn plain_array_with(&mut self, receiver: Value, args: &[Value]) -> Option<Value> {
        let index = args.first()?.as_int()?;
        let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let elements = self.array_search_elements(receiver)?;
        let position = at_position(index, elements.len(self.heap.element_arena()))?;
        if elements.iter(self.heap.element_arena()).any(|element| element.is_deleted()) {
            return None;
        }
        let mut values = smallvec::SmallVec::<[Value; INLINE_VALUES]>::new();
        values.extend(elements.iter(self.heap.element_arena()));
        values[position] = value;
        Some(self.array_of(&values))
    }
}

/// The element index `at(index)` reads in an array of `length` for an int32 `index`: a negative
/// index counts from the end; `None` past either end (`staged::strings::relative_index_row`).
#[inline(always)]
fn at_position(index: i32, length: usize) -> Option<usize> {
    crate::staged::strings::relative_index(i64::from(index), length, true)
}

/// The index a `lastIndexOf` search starts from in an array of `length`: the last index when
/// `fromIndex` is absent, else the int32 `fromIndex` clamped as the spec clamps it (a negative one
/// counts from the end), as the staged row `array_search::last_index_start_row` answers. Negative
/// when nothing is searched; `None` for any other `fromIndex`, whose ToIntegerOrInfinity could run
/// guest code.
#[inline(always)]
fn last_index_start(from: Option<Value>, length: usize) -> Option<isize> {
    let (present, from) = match from {
        None => (false, 0),
        Some(from) => (true, i64::from(from.as_int()?)),
    };
    let mut stage = crate::staged::Concrete::new(std::ptr::null());
    Some(crate::staged::array_search::last_index_start_row(
        &mut stage,
        present,
        from as u64,
        length as u64,
    ) as i64 as isize)
}
