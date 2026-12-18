//! Array builtins over dense backings: `concat` of arrays no `@@isConcatSpreadable` reaches,
//! and the present own elements a result is made of, read straight from the backing.
use super::*;
use quench_edge::ShapeId;
use crate::vm::cache_dependents::HeldCache;

/// The prototype links from `Array.prototype` to `Object.prototype`, whose layouts the proof holds.
const OBJECT_PROTOTYPE_CHAIN_DEPTH: u8 = 2;

/// A receiver `Vm::prove_dense` checked once: a plain array whose indices are all own data elements
/// of its backing, with its length. Only `prove_dense` makes one, so a native that takes it needs
/// no receiver check of its own. It holds the array's value rather than a borrow of its elements,
/// so it can be passed to a native that takes `&mut Vm`; it is used in the call that proved it,
/// with no guest code run in between.
#[derive(Clone, Copy)]
pub struct DenseReceiver {
    array: Value,
    length: usize,
}

impl DenseReceiver {
    /// The array the proof is about.
    pub(in crate::vm) fn array(self) -> Value {
        self.array
    }

    /// The array's length, which is the count of its elements.
    pub(in crate::vm) fn length(self) -> usize {
        self.length
    }
}

impl Vm {
    /// Proves `receiver` a plain dense array: `Some` where `array_search_elements` reads its
    /// indices in place and `own_array_length` gives its length. The proof checks no more than
    /// that; a native that needs writable or ordinary elements checks those itself.
    pub fn prove_dense(&self, receiver: Value) -> Option<DenseReceiver> {
        self.array_search_elements(receiver)?;
        let length = self.own_array_length(receiver)?;
        Some(DenseReceiver {
            array: receiver,
            length,
        })
    }

    /// The element backing of the array `proof` is about. `prove_dense` checked the backing's
    /// layout, so this is the array's own lookup and reads no flags again.
    pub(in crate::vm) fn proven_elements(
        &self,
        proof: DenseReceiver,
    ) -> Option<&crate::heap::ArrayElements> {
        Some(
            self.heap
                .array(proof.array)?
                .elements(&self.heap.extras_arena),
        )
    }

    /// IsConcatSpreadable of `item`, `symbol` being `@@isConcatSpreadable`.
    pub(super) fn concat_item_spreadable(
        &mut self,
        p: &ResidualProgram,
        item: Value,
        symbol: Value,
    ) -> Result<bool, JsError> {
        if self.concat_spreadable_absent(item, symbol) {
            // An Array no `@@isConcatSpreadable` reaches: the Get reads `undefined` and
            // IsArray holds.
            return Ok(true);
        }
        if !self.is_object_like(item) {
            return Ok(false);
        }
        let value = self.get_index(p, item, symbol)?;
        if value.is_undefined() {
            self.is_array(p, item)
        } else {
            Ok(self.truthy(value))
        }
    }

    /// `Array.prototype.slice` in place: an array receiver whose species is this realm's
    /// ArrayCreate, bounds that are undefined or immediate numbers (their ToNumber runs no
    /// guest code), and a range of present own data elements. The result is one new array
    /// of those values; `None` leaves every other call to `array_slice_native`.
    pub fn plain_array_slice(&mut self, receiver: DenseReceiver, args: &[Value]) -> Option<Value> {
        let range = crate::staged::array_slice::dense_range(args, receiver.length())?;
        if !self.array_species_is_array_create(receiver.array()) {
            return None;
        }
        self.array_of_dense_range(receiver, range)
    }

    /// A new array of the elements `range` of the dense array `source`, copied from its
    /// backing straight into the new array's: `None` where an index in `range` is not a present
    /// own data element.
    pub(super) fn array_of_dense_range(
        &mut self,
        source: DenseReceiver,
        range: std::ops::Range<usize>,
    ) -> Option<Value> {
        if range.is_empty() {
            return Some(self.array_of(&[]));
        }
        let elements = self
            .proven_elements(source)
            .filter(|elements| range.end <= elements.len(&self.heap.element_arena))?;
        if let Some(values) = elements.wide_values(&self.heap.element_arena) {
            let values = &values[range];
            // A backing whose every value is an int32 holds no hole: the count proves it.
            if !elements.holds_only_int32(&self.heap.element_arena)
                && values.iter().any(|value| value.is_deleted())
                && !(self
                    .heap
                    .array(source.array())
                    .is_some_and(|array| array.proto() == self.proto.array)
                    && self.chain_holds_no_index(self.proto.array))
            {
                return None;
            }
            // SAFETY: `source`'s backing is its own allocation or a nursery run behind the
            // cursor; making the new array's run bumps the cursor past it and frees, moves and
            // writes nothing of it, and no collection runs before the copy ends.
            let part = unsafe { std::slice::from_raw_parts(values.as_ptr(), values.len()) };
            return Some(
                self.heap
                    .alloc_literal_array_from_parts(self.proto.array, &[part]),
            );
        }
        if let Some(words) = elements.narrow_words(&self.heap.element_arena) {
            let words = &words[range];
            // SAFETY: as for a wide backing.
            return Some(unsafe { self.array_of_narrow_words(words.as_ptr(), words.len()) });
        }
        let mut values = smallvec::SmallVec::<[Value; 16]>::new();
        self.extend_present_dense(source.array(), range, &mut values)
            .then(|| self.array_of(&values))
    }

    /// A new array of the `len` narrow words at `words`, read at once: the narrow backing's run
    /// `array_of_dense_range` copies.
    ///
    /// # Safety
    /// `words` starts `len` live narrow words that the copy neither moves nor frees.
    unsafe fn array_of_narrow_words(&mut self, words: *const u32, len: usize) -> Value {
        self.heap
            .alloc_literal_array(self.proto.array, len, |index| {
                // SAFETY: as the caller guarantees, `index` is below `len`.
                Value::from_narrow(unsafe { *words.add(index) })
            })
    }

    /// `concat` when no step of it can be observed: ArraySpeciesCreate is this realm's
    /// ArrayCreate, and each item is a primitive, appended as one value, or an Array no
    /// `@@isConcatSpreadable` reaches whose elements are present own data elements, spread.
    /// The result is made at once from the values, as `slice`'s is; `None` leaves the
    /// algorithm to run step by step.
    pub fn array_concat_dense(&mut self, source: Value, args: &[Value]) -> Option<Value> {
        if !self.array_species_is_array_create(source) {
            return None;
        }
        let symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::IsConcatSpreadable)?;
        // Each item as one segment: a primitive is itself, an array its wide or narrow
        // backing, read in place when the result is made (`ConcatSegment`).
        let mut segments = smallvec::SmallVec::<[ConcatSegment; 4]>::new();
        let mut total = 0usize;
        for &item in std::slice::from_ref(&source).iter().chain(args) {
            let segment = match self.concat_segment(item, symbol) {
                Some(segment) => segment,
                None if !self.is_object_like(item) => ConcatSegment::Value(item),
                None => return self.array_concat_decoded(source, args, symbol),
            };
            total += segment.len();
            segments.push(segment);
        }
        (total <= MAX_ARRAY_LENGTH).then(|| self.array_of_segments(&segments, total))
    }

    /// A new array of `segments`' `total` values, one allocation of the exact length: each value
    /// is read from its backing as the result's run is filled, with no intermediate buffer.
    fn array_of_segments(&mut self, segments: &[ConcatSegment], total: usize) -> Value {
        if segments.iter().all(|segment| segment.values().is_some()) {
            let mut parts = smallvec::SmallVec::<[&[Value]; CONCAT_INLINE_PARTS]>::new();
            parts.extend(segments.iter().filter_map(|segment| segment.values()));
            return self
                .heap
                .alloc_literal_array_from_parts(self.proto.array, &parts);
        }
        let mut reader = ConcatReader {
            segments,
            segment: 0,
            offset: 0,
        };
        self.heap
            .alloc_literal_array(self.proto.array, total, |_| reader.next_value())
    }

    /// `item`'s segment of a `concat` result in one look at its record: an ordinary Array of
    /// this realm with no extras (so neither sparse nor of another length), no indexed or side
    /// descriptors, whose shape is proved free of `@@isConcatSpreadable`
    /// (`concat_spreadable_absent`), and a wide backing without holes or a narrow one. `None`
    /// for anything else, which the caller sorts out.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn concat_segment(&mut self, item: Value, symbol: Value) -> Option<ConcatSegment> {
        let array = self.heap.array(item)?;
        if array.has_extras()
            || array.is_arguments_object(&self.heap.extras_arena)
            || array.has_indexed_descriptors(&self.heap.extras_arena)
            || array.has_side_descriptors(&self.heap.extras_arena)
            || array.proto() != self.proto.array
        {
            return None;
        }
        let shape = array.shape();
        let elements = array.elements_if_backed(&self.heap.extras_arena)?;
        let segment = if let Some(values) = elements.wide_values(&self.heap.element_arena) {
            if !elements.holds_only_int32(&self.heap.element_arena) && values.iter().any(|value| value.is_deleted()) {
                return None;
            }
            ConcatSegment::Wide(values.as_ptr(), values.len())
        } else {
            let words = elements.narrow_words(&self.heap.element_arena)?;
            ConcatSegment::Narrow(words.as_ptr(), words.len())
        };
        self.concat_spreadable_absent_shape(shape, symbol)
            .then_some(segment)
    }

    /// `array_concat_dense` where an item's backing is neither wide nor narrow (doubles):
    /// every item decoded into one buffer, then copied into the result.
    #[cold]
    #[inline(never)]
    fn array_concat_decoded(
        &mut self,
        source: Value,
        args: &[Value],
        symbol: Value,
    ) -> Option<Value> {
        let mut values = smallvec::SmallVec::<[Value; 16]>::new();
        for item in std::iter::once(source).chain(args.iter().copied()) {
            if !self.is_object_like(item) {
                values.push(item);
                continue;
            }
            if !self.concat_spreadable_absent(item, symbol) {
                return None;
            }
            let length = self.own_array_length(item)?;
            if !self.extend_present_dense(item, 0..length, &mut values) {
                return None;
            }
        }
        (values.len() <= MAX_ARRAY_LENGTH).then(|| self.array_of(&values))
    }

    /// `present_dense_elements` of `range` appended to `out`, decoded from the backing in place
    /// rather than copied into a vector first; `false` (with `out` partly grown) where an index
    /// in `range` is not a present own data element.
    pub(super) fn extend_present_dense<const N: usize>(
        &self,
        this: Value,
        range: std::ops::Range<usize>,
        out: &mut smallvec::SmallVec<[Value; N]>,
    ) -> bool {
        if range.start >= range.end {
            return true;
        }
        let Some(elements) = self
            .array_search_elements(this)
            .filter(|elements| range.end <= elements.len(&self.heap.element_arena))
        else {
            return false;
        };
        // A wide backing is copied and a narrow one decoded word by word, which holds no
        // hole; only another form reads value by value.
        if let Some(values) = elements.wide_values(&self.heap.element_arena) {
            let values = &values[range];
            append_values(out, values.len(), |index| values[index]);
            return elements.holds_only_int32(&self.heap.element_arena) || !values.iter().any(|value| value.is_deleted());
        }
        if let Some(words) = elements.narrow_words(&self.heap.element_arena) {
            let words = &words[range];
            append_values(out, words.len(), |index| Value::from_narrow(words[index]));
            return true;
        }
        let start = out.len();
        out.extend(elements.range(&self.heap.element_arena, range));
        !out[start..].iter().any(|value| value.is_deleted())
    }

    /// Whether `item` is an ordinary Array of this realm that no `@@isConcatSpreadable` reaches:
    /// neither its own shape nor `Array.prototype` nor `Object.prototype` (the whole chain) has
    /// the key. Then `Get(item, @@isConcatSpreadable)` reads `undefined` without running guest
    /// code and IsArray holds, so `concat` spreads it. A proof for the item's shape holds while
    /// the dependency on the two prototypes holds: a change to either one's layout retires it.
    pub(super) fn concat_spreadable_absent(&mut self, item: Value, symbol: Value) -> bool {
        let Some(array) = self.heap.array(item) else {
            return false;
        };
        if array.is_arguments_object(&self.heap.extras_arena)
            || array.has_side_descriptors(&self.heap.extras_arena)
            || array.proto() != self.proto.array
        {
            return false;
        }
        let shape = array.shape();
        self.concat_spreadable_absent_shape(shape, symbol)
    }

    /// `concat_spreadable_absent` for an ordinary Array of `shape`: the recorded proof for that
    /// shape answers while it is not cleared (its dependent holds), else the proof is made.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn concat_spreadable_absent_shape(&mut self, shape: ShapeId, symbol: Value) -> bool {
        let proved = self
            .proof
            .concat_spreadable
            .borrow()
            .as_ref()
            .and_then(|held| held.with(|proved| *proved == shape))
            .unwrap_or(false);
        proved || self.prove_concat_spreadable_absent(shape, symbol)
    }

    #[cold]
    #[inline(never)]
    fn prove_concat_spreadable_absent(&mut self, shape: ShapeId, symbol: Value) -> bool {
        let key = PropertyKey::symbol(symbol);
        if self.shape_is_dictionary(shape) || self.property_shape_slot(shape, key).is_some() {
            return false;
        }
        let (array_proto, object_proto) = (self.proto.array, self.proto.object);
        let lacks = |vm: &Self, holder: Value, parent: Value| {
            vm.object_data(holder).is_some_and(|data| {
                data.proto() == parent
                    && !vm.shape_is_dictionary(data.shape())
                    && vm.property_shape_slot(data.shape(), key).is_none()
            })
        };
        if !lacks(self, array_proto, object_proto) || !lacks(self, object_proto, Value::NULL) {
            return false;
        }
        // The finding rests on the layouts of `Array.prototype` and `Object.prototype`, its
        // prototype: the dependent clears the proof when one of them changes.
        let Some(held) = HeldCache::hold(shape, |dependent| {
            self.hold_chain(array_proto, OBJECT_PROTOTYPE_CHAIN_DEPTH, dependent)
        }) else {
            return false;
        };
        *self.proof.concat_spreadable.borrow_mut() = Some(held);
        true
    }

    /// Whether `value` is this realm's `Array`, the constructor ArrayCreate stands for.
    pub fn realm_array_constructor(&self, value: Value) -> bool {
        matches!(
            self.heap.function(value),
            Some(record) if record.kind() == FunctionKind::Native(Native::Array) && self.record_realm(record) == self.realm.globals
        )
    }
}

/// Appends the `len` values `value` gives for each index to `out`, after one reservation:
/// SmallVec's `extend` and `extend_from_slice` check capacity or shift per call.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn append_values<const N: usize>(
    out: &mut smallvec::SmallVec<[Value; N]>,
    len: usize,
    value: impl Fn(usize) -> Value,
) {
    out.reserve(len);
    let start = out.len();
    // SAFETY: the reservation holds `len` values past `start`, each written before `set_len`
    // admits it; a `Value` is `Copy`, so nothing is dropped.
    unsafe {
        let base = out.as_mut_ptr().add(start);
        for index in 0..len {
            base.add(index).write(value(index));
        }
        out.set_len(start + len);
    }
}

/// One item of `array_concat_dense`'s result: a primitive, or a dense array's backing, wide
/// or narrow, with its length.
#[derive(Clone, Copy)]
enum ConcatSegment {
    Value(Value),
    Wide(*const Value, usize),
    Narrow(*const u32, usize),
}

/// The segments `array_of_segments` holds inline before a `concat` result's parts spill to the heap.
const CONCAT_INLINE_PARTS: usize = 4;

/// The values of a `concat` result in order, read from its segments: each call gives the next.
struct ConcatReader<'a> {
    segments: &'a [ConcatSegment],
    segment: usize,
    offset: usize,
}

impl ConcatReader<'_> {
    /// The next value of the result, moving past the segments already read through.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn next_value(&mut self) -> Value {
        while self.offset >= self.segments[self.segment].len() {
            self.segment += 1;
            self.offset = 0;
        }
        let value = self.segments[self.segment].get(self.offset);
        self.offset += 1;
        value
    }
}

impl ConcatSegment {
    /// The segment as a slice of plain values: a primitive's one value, or a wide backing's
    /// values. `None` for a narrow backing, whose words decode one by one.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn values(&self) -> Option<&[Value]> {
        match self {
            Self::Value(value) => Some(std::slice::from_ref(value)),
            // SAFETY: as for `get`: the backing is still the array's, read before any write or
            // collection, and the result's allocation is written with no collection.
            Self::Wide(base, len) => Some(unsafe { std::slice::from_raw_parts(*base, *len) }),
            Self::Narrow(..) => None,
        }
    }

    /// The value at `offset`, below `len`, of this segment.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn get(self, offset: usize) -> Value {
        // SAFETY: `offset` is below the backing's length, and each backing is still the array's:
        // nothing ran since it was read, and the result's run is written with no collection.
        match self {
            Self::Value(value) => value,
            Self::Wide(base, _) => unsafe { *base.add(offset) },
            Self::Narrow(base, _) => Value::from_narrow(unsafe { *base.add(offset) }),
        }
    }

    /// The values this segment adds to the result.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn len(self) -> usize {
        match self {
            Self::Value(_) => 1,
            Self::Wide(_, len) | Self::Narrow(_, len) => len,
        }
    }
}
