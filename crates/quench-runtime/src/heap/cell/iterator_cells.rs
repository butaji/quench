//! Iterator and async-iterator cells: their kinds, helper state and protocol caches.

use super::*;
use crate::bitset::BitSet;
use crate::heap::Heap;
use crate::heap::side_arena::NO_PART;

#[derive(Clone, Copy, Debug)]
pub(crate) enum ArrayFromAsyncAwait {
    IteratorStep,
    ArrayLikeValue,
    MapperResult,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ArrayFromAsyncState {
    pub(crate) output: Value,
    pub(crate) iterator: Option<Value>,
    pub(crate) result: Value,
    pub(crate) mapper: Option<Value>,
    pub(crate) this_arg: Value,
    pub(crate) index: usize,
    pub(crate) array_like: Option<(Value, usize)>,
    pub(crate) awaiting: ArrayFromAsyncAwait,
}

/// A function's kind: the decoded view of its record's `KindWords` (`FunctionRecord::kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FunctionKind {
    User(ProgramId, u32),
    Native(Native),
}

/// One byte, the array values kinds first (`VALUES_KINDS`), so compiled code tests a record's kind
/// with one compare (`NATIVE_ITERATOR_LAYOUT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum IteratorKind {
    Array,
    ArrayValues,
    ArrayKeys,
    ArrayEntries,
    String,
    MapKeys,
    MapValues,
    MapEntries,
    SetValues,
    SetEntries,
    Protocol,
    RegExpStringMatchAll,
    IntlSegments,
    Map,
    Filter,
    Take,
    Drop,
    FlatMap,
    Concat,
    Zip,
    Generator,
    AsyncFromSync,
    AsyncGenerator,
}

impl IteratorKind {
    /// Every kind in discriminant order: `ALL[n]` has discriminant `n`.
    const ALL: [IteratorKind; 23] = [
        Self::Array,
        Self::ArrayValues,
        Self::ArrayKeys,
        Self::ArrayEntries,
        Self::String,
        Self::MapKeys,
        Self::MapValues,
        Self::MapEntries,
        Self::SetValues,
        Self::SetEntries,
        Self::Protocol,
        Self::RegExpStringMatchAll,
        Self::IntlSegments,
        Self::Map,
        Self::Filter,
        Self::Take,
        Self::Drop,
        Self::FlatMap,
        Self::Concat,
        Self::Zip,
        Self::Generator,
        Self::AsyncFromSync,
        Self::AsyncGenerator,
    ];

    /// The kind with this code: the `u8` an `IteratorRecord` keeps it as. `None` for an unknown code.
    #[inline]
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.get(usize::from(code)).copied()
    }

    /// This kind's code: its discriminant, which `from_code` takes back.
    #[inline]
    pub const fn code(self) -> u8 {
        self as u8
    }

    #[inline]
    pub(crate) fn is_array_iterator(self) -> bool {
        matches!(
            self,
            Self::Array | Self::ArrayKeys | Self::ArrayValues | Self::ArrayEntries
        )
    }

    /// An array iterator whose step yields the element itself: `values()` and the default.
    #[inline]
    pub(crate) fn is_array_values_iterator(self) -> bool {
        (self as u8) < Self::VALUES_KINDS
    }

    /// The kinds below this one step an array's own values: the default and `values()`.
    pub(crate) const VALUES_KINDS: u8 = Self::ArrayKeys as u8;

    #[inline]
    pub(crate) fn is_collection_iterator(self) -> bool {
        matches!(
            self,
            Self::MapKeys | Self::MapValues | Self::MapEntries | Self::SetValues | Self::SetEntries
        )
    }
}

#[derive(Clone, Debug)]
pub enum IteratorHelper {
    RegExpStringMatchAll {
        input: Value, // The string matched, the value each step passes to `exec`.
        global: bool,
        unicode: bool,
    },
    Map {
        callback: Value,
        index: usize,
    },
    Filter {
        callback: Value,
        index: usize,
    },
    Take {
        remaining: f64,
    },
    Drop {
        remaining: f64,
    },
    FlatMap {
        callback: Value,
        index: usize,
        inner: Option<Value>,
    },
    Concat {
        items: Vec<Value>,
        methods: Vec<Value>,
        opened: Vec<Option<Value>>,
        next_item: usize,
        active: Option<Value>,
    },
    Zip {
        iterators: Vec<Value>,
        padding: Vec<Value>,
        mode: IteratorZipMode,
        keys: Option<Vec<Value>>,
        opened: BitSet,
        done: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum IteratorZipMode {
    Shortest,
    Longest,
    Strict,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IteratorConsumer {
    Reduce,
    ToArray,
    ForEach,
    Every,
    Find,
    Some,
}

/// An iterator's protocol caches and the ids of its helper state and generator record, which
/// the heap's slabs hold (`Heap::iterator_helpers`, `Heap::generators`). Needed by helpers,
/// wrapped iterators and generators, while built-in stepping only reads `source`, `kind`,
/// `index` and `done`.
#[quench_macros::test_visible]
#[derive(Debug, Clone)]
#[repr(C)]
pub struct IteratorExt {
    /// The cached `next` method, meaningful only while `flags` has `NEXT_METHOD_PRESENT`.
    next_method_value: Value,
    /// Upper half of the iterator position; nonzero only for array-likes iterated past
    /// 2^32 elements, whose lengths reach 2^53 - 1.
    pub(crate) position_high: u32,
    /// The helper state in `Heap::iterator_helpers`; `NO_PART` for none.
    pub(crate) helper: u32,
    /// The generator record in `Heap::generators`; `NO_PART` for none.
    pub generator: u32,
    /// Bit `NEXT_METHOD_PRESENT`: the record caches a `next` method. Every other bit is zero.
    flags: u32,
    /// The `HelperPhase` code (`HelperPhase::code`): where `helper` is in its life.
    helper_phase: u8,
    /// Zeroed padding to the record's 8-byte alignment, so an image never carries uninitialised bytes.
    pad: [u8; PAD_BYTES],
}

/// Zeroed padding bytes at the end of an iterator extension.
const PAD_BYTES: usize = 7;

/// The `flags` bit a cached `next` method sets.
const NEXT_METHOD_PRESENT: u32 = 1;

impl Default for IteratorExt {
    fn default() -> Self {
        Self {
            next_method_value: Value::UNDEFINED,
            position_high: 0,
            helper: NO_PART,
            generator: NO_PART,
            flags: 0,
            helper_phase: HelperPhase::Fresh.code(),
            pad: [0; PAD_BYTES],
        }
    }
}

// SAFETY: an iterator extension is field by field: `next_method_value` is a `Value` word (no
// address, every bit pattern valid); `position_high`, `helper`, `generator` and `flags` are integers;
// `helper_phase` is a code and `flags` a set of bits, both checked by `has_valid_codes`; `pad` is
// zeroed by `default`. `repr(C)` lays them at 0, 8, 12, 16, 20, 24 and 25 with no gap. No drop glue.
unsafe impl crate::heap::side_arena::Relocatable for IteratorExt {}

impl IteratorExt {
    /// An extension whose helper state is `helper`, with no `next` method cached.
    pub(crate) fn with_helper(helper: u32) -> Self {
        Self {
            helper,
            ..Self::default()
        }
    }

    /// An extension caching `next_method`, which is none for no cached method.
    pub(crate) fn with_next_method(next_method: Option<Value>) -> Self {
        let mut ext = Self::default();
        ext.set_next_method(next_method);
        ext
    }

    /// The cached `next` method, or `None` when the record caches none.
    #[inline]
    pub(crate) fn next_method(&self) -> Option<Value> {
        (self.flags & NEXT_METHOD_PRESENT != 0).then_some(self.next_method_value)
    }

    /// Caches `next_method`, or forgets the cached method for `None`.
    #[inline]
    pub(crate) fn set_next_method(&mut self, next_method: Option<Value>) {
        self.flags = match next_method {
            Some(value) => {
                self.next_method_value = value;
                NEXT_METHOD_PRESENT
            }
            None => 0,
        };
    }

    /// Where `helper` is in its life, decoded from its code.
    #[inline]
    pub(crate) fn helper_phase(&self) -> HelperPhase {
        match HelperPhase::from_code(self.helper_phase) {
            Some(phase) => phase,
            None => unreachable!("an iterator record holds an unknown helper phase code"),
        }
    }

    #[inline]
    pub(crate) fn set_helper_phase(&mut self, phase: HelperPhase) {
        self.helper_phase = phase.code();
    }

    /// Whether the phase code decodes and `flags` holds only its defined bit, for a restored record.
    pub(crate) fn has_valid_codes(&self) -> bool {
        self.flags & !NEXT_METHOD_PRESENT == 0
            && HelperPhase::from_code(self.helper_phase).is_some()
    }

    /// Whether the record is a generator's, which its `generator` id names.
    #[inline]
    pub fn has_generator(&self) -> bool {
        self.generator != NO_PART
    }

    /// The full position whose low half is the cell's `index`.
    #[inline]
    pub fn position(&self, low: u32) -> usize {
        ((u64::from(self.position_high) << u32::BITS) | u64::from(low)) as usize
    }

    /// Splits `position` between the cell's `index` and this box.
    #[inline]
    pub fn store_position(&mut self, low: &mut u32, position: usize) {
        let position = position as u64;
        *low = position as u32;
        self.position_high = (position >> u32::BITS) as u32;
    }
}

impl Heap {
    /// The helper state of iterator `value`, or `None` when it runs no helper.
    pub(crate) fn iterator_helper(&self, value: Value) -> Option<&IteratorHelper> {
        let id = self.iterator(value)?.ext.helper;
        self.iterator_helpers.get(id).map(Box::as_ref)
    }

    /// `iterator_helper`, mutably.
    pub(crate) fn iterator_helper_mut(&mut self, value: Value) -> Option<&mut IteratorHelper> {
        let id = self.iterator(value)?.ext.helper;
        self.iterator_helpers.get_mut(id).map(Box::as_mut)
    }

    /// The generator record of iterator `value`, or `None` when it is no generator's.
    pub fn iterator_generator(
        &self,
        value: Value,
    ) -> Option<&crate::vm::activation::GeneratorRecord> {
        let id = self.iterator(value)?.ext.generator;
        self.generators.get(id).map(Box::as_ref)
    }

    /// `iterator_generator`, mutably.
    pub fn iterator_generator_mut(
        &mut self,
        value: Value,
    ) -> Option<&mut crate::vm::activation::GeneratorRecord> {
        // The record's frame is the iterator's edges: a write to it passes the iterator's barrier.
        let id = self.iterator_mut(value)?.ext.generator;
        self.generators.get_mut(id).map(Box::as_mut)
    }

    /// Boxes `helper` in `iterator_helpers`, for an iterator record's `helper` id.
    pub fn alloc_iterator_helper(&mut self, helper: IteratorHelper) -> u32 {
        self.iterator_helpers
            .insert(Box::new(helper))
            .expect("box slab ids exhausted")
    }

    /// Boxes `record` in `generators`, for an iterator record's `generator` id.
    pub fn alloc_generator(&mut self, record: crate::vm::activation::GeneratorRecord) -> u32 {
        self.generators
            .insert(Box::new(record))
            .expect("box slab ids exhausted")
    }
}
