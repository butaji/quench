//! Record cells of collections, iterators, functions and views.

use super::*;

/// A Map or a Set: its ordinary object and its entries. The heap keeps it in the collection
/// record family (`Heap::map_entries`, `Heap::set_entries`).
#[derive(Debug)]
pub(crate) struct CollectionRecord {
    pub(crate) object: Object,
    pub(crate) entries: CollectionStorage,
}

/// The entries of a `CollectionRecord`: a Map's key-value pairs or a Set's values, held in the
/// collection arenas as the record names them (`ArenaEntries`).
#[derive(Clone, Debug)]
pub enum CollectionStorage {
    Map(super::super::ArenaEntries),
    Set(super::super::ArenaEntries),
}

impl CollectionStorage {
    /// The record naming this collection's runs and counts, whichever kind it is.
    #[inline]
    pub(crate) fn record(&self) -> &super::super::ArenaEntries {
        match self {
            Self::Map(entries) | Self::Set(entries) => entries,
        }
    }

    /// The record naming this collection's runs and counts, mutably.
    #[inline]
    pub(crate) fn record_mut(&mut self) -> &mut super::super::ArenaEntries {
        match self {
            Self::Map(entries) | Self::Set(entries) => entries,
        }
    }

    /// The entry storage this collection owns, which allocation and live weight charge
    /// (`Cell::payload_bytes`).
    #[inline]
    pub(crate) fn payload_bytes(&self) -> usize {
        self.record().payload_bytes()
    }
}

impl CollectionRecord {
    /// The payload a Map or Set owns: its entries. A full sweep sums it over the survivors and a
    /// restore recounts it over the restored records.
    #[inline]
    pub(crate) fn payload_bytes(&self) -> usize {
        self.entries.payload_bytes()
    }

    /// The kind a Map or Set reports as.
    #[inline]
    pub(crate) fn cell_kind(&self) -> super::super::CellKind {
        match self.entries {
            CollectionStorage::Map(_) => super::super::CellKind::Map,
            CollectionStorage::Set(_) => super::super::CellKind::Set,
        }
    }
}

/// An iterator object: built-in iterators, iterator helpers and generators. The heap keeps
/// it in the iterator record family (`Heap::iterator`).
#[derive(Debug)]
pub struct IteratorRecord {
    pub object: Object,
    pub source: Value,
    pub kind: IteratorKind,
    /// Low half of the position within `source`; `IteratorExt::position` joins it with
    /// the upper half.
    pub index: u32,
    pub done: bool,
    pub ext: IteratorExt,
}

impl IteratorRecord {
    /// A suspended generator's program, which stays alive with it.
    pub(crate) fn program_references(&self, mut visit: impl FnMut(ProgramId)) {
        if let Some(continuation) = self
            .ext
            .generator
            .as_ref()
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
/// runtime's `Object`, `FunctionKind` and `Value`, so its fields are named there.
pub type FunctionRecord = crate::staged::record_heads::FunctionRecord<Object, FunctionKind, Value>;

impl FunctionRecord {
    /// The program whose code this function runs, which keeps that program alive.
    #[inline]
    pub(crate) fn program(&self) -> Option<ProgramId> {
        match self.kind {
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
