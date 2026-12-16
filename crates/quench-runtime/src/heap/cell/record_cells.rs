//! Record cells of collections, iterators, functions and views.

use super::*;
use crate::heap::slab::Slab;
use crate::heap::collection_entries::payload_bytes_of;
use crate::staged::record_heads::CollectionHead;
use quench_facts::collection::ArenaEntries;
use crate::staged::record_heads::{KindWords, USER_FUNCTION_CODE};

/// The `CollectionRecord::tag` of a Map.
pub(crate) const MAP_TAG: u8 = 0;
/// The `CollectionRecord::tag` of a Set.
pub(crate) const SET_TAG: u8 = 1;

/// A Map or a Set: its ordinary object, its tag and its entries (`staged::record_heads::CollectionHead`).
pub(crate) type CollectionRecord = CollectionHead<Object, ArenaEntries>;

// SAFETY: a collection record is its object, a tag (checked to be a Map's or a Set's by
// `validate_restored_codes`), zeroed padding, and the entries' run ids and counts: no address, every
// bit pattern valid, no drop glue. A walked collection is refused before the image is taken.
unsafe impl crate::heap::side_arena::Relocatable for CollectionRecord {}

/// Zeroed padding after a collection record's tag.
const COLLECTION_PAD_BYTES: usize = 3;
/// Zeroed padding from an iterator record's object to its source.
const ITERATOR_PAD_BYTES: usize = 4;
/// Zeroed padding from an iterator's flags to its index.
const ITERATOR_PAD_DONE_BYTES: usize = 2;

impl CollectionRecord {
    /// A Map's record over `entries`, or a Set's when `map` is false.
    #[inline]
    pub(crate) fn new(object: Object, map: bool, entries: ArenaEntries) -> Self {
        let tag = if map { MAP_TAG } else { SET_TAG };
        Self { object, tag, pad: [0; COLLECTION_PAD_BYTES], entries }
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
        payload_bytes_of(&self.entries)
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
    pad: [u8; ITERATOR_PAD_BYTES],
    pub source: Value,
    /// The `IteratorKind` code (`IteratorKind::code`); `kind()` decodes it.
    pub kind: u8,
    /// 1 once the iterator is done, else 0: `is_done` and `set_done` read and write it.
    pub(in crate::heap) done: u8,
    /// Zeroed padding from the flags to `index`'s alignment.
    pad_done: [u8; ITERATOR_PAD_DONE_BYTES],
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
    pub fn new(object: Object, source: Value, kind: u8, ext: IteratorExt) -> Self {
        Self {
            object,
            pad: [0; ITERATOR_PAD_BYTES],
            source,
            kind,
            done: 0,
            pad_done: [0; ITERATOR_PAD_DONE_BYTES],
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
        generators: &Slab<Box<crate::vm::activation::GeneratorRecord>>,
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

    /// A name belongs to the native instance. Changing or deleting its public
    /// property never changes this atom. The record stays the same size.
    #[inline]
    pub(crate) fn named_native(object: Object, native: Native, env: Value, name: Atom) -> Self {
        let mut record = Self::new(object, FunctionKind::Native(native), env);
        record.store_native_name(name);
        record
    }

    #[inline]
    pub(crate) fn native_name(&self) -> Option<Atom> {
        (self.kind.code != USER_FUNCTION_CODE && self.kind.b == 1).then(|| Atom::from_raw(self.kind.a))
    }

    /// Validate the native payload at the image boundary, before atom lookup.
    pub(crate) fn valid_native_name(&self, atom_count: usize) -> bool {
        match self.kind.b {
            0 => self.kind.a == 0,
            1 => (self.kind.a as usize) < atom_count,
            _ => false,
        }
    }

    /// A user function owns both words for its program and function index.
    pub(crate) fn store_native_name(&mut self, name: Atom) -> bool {
        if self.kind.code == USER_FUNCTION_CODE {
            return false;
        }
        self.kind.a = name.raw();
        self.kind.b = 1;
        true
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
