//! Record cells of collections, iterators, functions and views.

use super::*;
use crate::heap::ArenaEntries;
use crate::heap::box_slab::BoxSlab;
use crate::staged::record_heads::{KindWords, USER_FUNCTION_CODE};

/// The `CollectionRecord::tag` of a Map.
pub(crate) const MAP_TAG: u8 = 0;
/// The `CollectionRecord::tag` of a Set.
pub(crate) const SET_TAG: u8 = 1;

/// A Map or a Set: its ordinary object, its tag (`MAP_TAG` or `SET_TAG`) and its entries: the runs the
/// collection arenas hold, as the record names them (`ArenaEntries`). The heap keeps it in the collection
/// record family (`Heap::collection_records`).
#[derive(Debug)]
#[repr(C)]
pub(crate) struct CollectionRecord {
    pub(crate) object: Object,
    pub(crate) tag: u8,
    /// Zeroed padding up to the entries' alignment, so an image never carries uninitialised bytes.
    pad: [u8; 3],
    pub(crate) entries: ArenaEntries,
}

// SAFETY: a collection record is its object, a tag (checked to be a Map's or a Set's by
// `validate_restored_codes`), zeroed padding, and the entries' run ids and counts: no address, every
// bit pattern valid, no drop glue. A walked collection is refused before the image is taken.
unsafe impl crate::heap::side_arena::Relocatable for CollectionRecord {}

impl CollectionRecord {
    /// A Map's record over `entries`, or a Set's when `map` is false.
    #[inline]
    pub(crate) fn new(object: Object, map: bool, entries: ArenaEntries) -> Self {
        let tag = if map { MAP_TAG } else { SET_TAG };
        Self { object, tag, pad: [0; 3], entries }
    }

    /// Whether this record is a Map, not a Set.
    #[inline]
    pub(crate) fn is_map(&self) -> bool {
        self.tag == MAP_TAG
    }

    /// The record naming this collection's runs and counts.
    #[inline]
    pub(crate) fn entries(&self) -> &ArenaEntries {
        &self.entries
    }

    /// The record naming this collection's runs and counts, mutably.
    #[inline]
    pub(crate) fn entries_mut(&mut self) -> &mut ArenaEntries {
        &mut self.entries
    }

    /// The payload a Map or Set owns: its entries. A full sweep sums it over the survivors and a
    /// restore recounts it over the restored records.
    #[inline]
    pub(crate) fn payload_bytes(&self) -> usize {
        self.entries.payload_bytes()
    }

    /// The kind a Map or Set reports as.
    #[inline]
    pub(crate) fn cell_kind(&self) -> super::super::CellKind {
        if self.is_map() {
            super::super::CellKind::Map
        } else {
            super::super::CellKind::Set
        }
    }
}

/// An iterator object: built-in iterators, iterator helpers and generators. The heap keeps
/// it in the iterator record family (`Heap::iterator`).
#[derive(Debug)]
#[repr(C)]
pub struct IteratorRecord {
    pub object: Object,
    /// Zeroed padding from the object's 4-byte alignment to `source`'s 8.
    pad: [u8; 4],
    pub source: Value,
    /// The `IteratorKind` code (`IteratorKind::code`); `kind()` decodes it.
    pub kind: u8,
    /// 1 once the iterator is done, else 0: `is_done` and `set_done` read and write it.
    pub(in crate::heap) done: u8,
    /// Zeroed padding from the flags to `index`'s alignment.
    pad_done: [u8; 2],
    /// Low half of the position within `source`; `IteratorExt::position` joins it with
    /// the upper half.
    pub index: u32,
    pub ext: IteratorExt,
}

// SAFETY: an iterator record is field by field: `object` is an `Object` (no address, `Relocatable`);
// `pad` and `pad_done` are zeroed by `new`; `source` is a `Value` word; `kind` is an `IteratorKind`
// code and `done` a 0-or-1 flag, both checked by `has_valid_codes`; `index` is an integer; `ext` is
// an `IteratorExt` (its own impl). `repr(C)` lays them at 0, 16, 24, 25, 28 and 32, the pads
// filling the gaps, so the record is 64 bytes with no other gap. No drop glue.
unsafe impl crate::heap::side_arena::Relocatable for IteratorRecord {}
const _: () = assert!(size_of::<IteratorRecord>() == 64 && size_of::<IteratorExt>() == 32);

impl IteratorRecord {
    /// A record of `kind` over `source`, not yet started: index 0, not done.
    pub(crate) fn new(object: Object, source: Value, kind: u8, ext: IteratorExt) -> Self {
        Self {
            object,
            pad: [0; 4],
            source,
            kind,
            done: 0,
            pad_done: [0; 2],
            index: 0,
            ext,
        }
    }

    /// Whether the iterator is done.
    #[inline]
    pub fn is_done(&self) -> bool {
        self.done != 0
    }

    #[inline]
    pub fn set_done(&mut self, done: bool) {
        self.done = u8::from(done);
    }

    /// Whether the kind and done codes decode and the extension's codes are valid, for a restored
    /// record (`validate_restored_codes`).
    pub(crate) fn has_valid_codes(&self) -> bool {
        IteratorKind::from_code(self.kind).is_some() && self.done <= 1 && self.ext.has_valid_codes()
    }

    /// The kind this record's code names. A restore checks every code (`validate_restored_codes`), so a
    /// record in the heap always decodes.
    #[inline]
    pub fn kind(&self) -> IteratorKind {
        match IteratorKind::from_code(self.kind) {
            Some(kind) => kind,
            None => unreachable!("an iterator record holds an unknown kind code"),
        }
    }

    /// A suspended generator's program, which stays alive with it.
    pub(crate) fn program_references(
        &self,
        generators: &BoxSlab<crate::vm::activation::GeneratorRecord>,
        mut visit: impl FnMut(ProgramId),
    ) {
        if let Some(continuation) = generators
            .get(self.ext.generator)
            .and_then(|generator| generator.continuation())
        {
            visit(continuation.program());
        }
    }
}

/// A function: its ordinary object, creation realm, code and closure environment. The
/// heap keeps it in the function record family (`Heap::function`), where a dead closure
/// costs its occupancy bit; a heap whose record range is unavailable boxes it in a
/// `Cell::Function` slot. Its layout is `staged::record_heads::FunctionRecord`, instantiated with the
/// runtime's `Object`, `KindWords` and `Value`. Its kind is read and written through `kind` and `set_kind`.
pub type FunctionRecord = crate::staged::record_heads::FunctionRecord<Object, KindWords, Value>;

// SAFETY: a function record is its `Object` (no address), its `KindWords` (a native's code or the user
// code, with a program id and function index: integers that `validate_restored_codes` decodes), and a
// `Value` word naming heap slots by index. `repr(C)` lays them at 0, 12 and 24 with no gaps; `KindWords`
// zeroes its pad. No drop glue.
unsafe impl crate::heap::side_arena::Relocatable for FunctionRecord {}

/// The code of a user function's `KindWords` is `USER_FUNCTION_CODE`, which no native takes.
const _: () = assert!((Native::COUNT as usize) < USER_FUNCTION_CODE as usize);

impl FunctionRecord {
    /// A record of `kind` over `object` and `env`.
    #[inline]
    pub fn new(object: Object, kind: FunctionKind, env: Value) -> Self {
        let mut record = Self {
            object,
            kind: KindWords::default(),
            env,
        };
        record.set_kind(kind);
        record
    }

    /// The kind this record holds, decoded from its words. A restore checks every code
    /// (`validate_restored_codes`), so a record in the heap always decodes.
    #[inline]
    pub fn kind(&self) -> FunctionKind {
        match self.kind.code {
            USER_FUNCTION_CODE => FunctionKind::User(ProgramId::from_raw(self.kind.a), self.kind.b),
            code => match Native::from_code(code) {
                Some(native) => FunctionKind::Native(native),
                None => unreachable!("a function record holds an unknown kind code"),
            },
        }
    }

    /// Stores `kind` as this record's words.
    #[inline]
    pub fn set_kind(&mut self, kind: FunctionKind) {
        self.kind = match kind {
            FunctionKind::User(program, function) => KindWords {
                code: USER_FUNCTION_CODE,
                pad: 0,
                a: program.raw(),
                b: function,
            },
            FunctionKind::Native(native) => KindWords {
                code: native.code(),
                pad: 0,
                a: 0,
                b: 0,
            },
        };
    }

    /// The program whose code this function runs, which keeps that program alive.
    #[inline]
    pub(crate) fn program(&self) -> Option<ProgramId> {
        match self.kind() {
            FunctionKind::User(program, _) => Some(program),
            FunctionKind::Native(_) => None,
        }
    }

    /// The creation realm this function carries when it is not the VM's main realm; `None`
    /// means the main realm (`Vm::record_realm`).
    #[inline]
    pub(crate) fn realm_override(&self, extras: &impl ExtrasRead) -> Option<Value> {
        self.object.function_realm_override(extras)
    }

    /// The record with `realm` stored as its creation realm, whatever `realm` is (`Value::NULL`
    /// included). `Vm::alloc_function_in` stores one only off the main realm.
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn with_realm(mut self, realm: Value) -> Self {
        self.object.set_function_realm_override(realm);
        self
    }
}

/// A typed array's or DataView's ordinary object and byte offset into its buffer, boxed
/// together so the view cell keeps four words. The native prefix comes first: a typed array's
/// table entry (`TypedViewTable`) addresses it, and `NATIVE_TYPED_ARRAY_LAYOUT` names its fields.
#[quench_macros::test_visible]
#[derive(Debug)]
#[repr(C)]
pub(crate) struct BufferViewObject {
    pub(crate) native: super::super::typed_view::NativeView,
    pub(crate) object: Object,
    pub(crate) offset: usize,
}

/// Where the native prefix starts in a view record: the record's address itself.
pub(in crate::heap) const NATIVE_VIEW_OFFSET: usize =
    std::mem::offset_of!(BufferViewObject, native);

impl std::ops::Deref for BufferViewObject {
    type Target = Object;
    fn deref(&self) -> &Object {
        &self.object
    }
}

impl std::ops::DerefMut for BufferViewObject {
    fn deref_mut(&mut self) -> &mut Object {
        &mut self.object
    }
}
