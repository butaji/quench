//! Object extras: the cold fields of an object, and its exotic, branded and host state.

use super::*;
use crate::bitset::{BitSet, INLINE_WORDS};
use crate::heap::extras_arena::ExtrasRecord;
use crate::heap::side_arena::ArenaId;

/// A prototype starts in setup mode; named native-info lookup makes its
/// accessor layout observable through getter-free diagnostic reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PrototypeLookupState {
    #[default]
    Ordinary,
    Setup,
    Ready,
}

/// The extras of exotic, branded, host and module objects, and of prototypes (their lookup state
/// and watch), which the object's `ExtrasRecord` names by index (the rare slab). The watch holds a
/// table's address, so it lives here and not in the relocatable record.
#[derive(Clone, Debug, Default)]
pub(crate) struct RareExtras {
    /// A prototype starts in setup mode; named native-info lookup makes its accessor layout
    /// observable through getter-free diagnostic reads.
    pub(super) prototype_lookup: PrototypeLookupState,
    /// A prototype's subject in its heap's dependency table, which its layout and element
    /// changes retire (`Object::note_prototype_layout_change`).
    pub(super) watch: super::super::dependencies::Watch,
    /// An arguments object's mapping of its first arguments to parameters: argument `i` aliases
    /// parameter `i` while bit `i` is set (a deletion clears it); bits past the set are unmapped.
    pub(super) arguments_map: Option<Box<BitSet>>,
    /// The depth of the lane activation whose window holds this arguments object, as its latest
    /// push recorded it (`Vm::record_window_owner`); stale once that activation ends, which its
    /// reader checks against the activation's own binding.
    pub(super) window_depth: Option<u32>,
    pub(super) brand: ObjectBrand,
    pub(super) external_address: Option<usize>,
    pub(super) boxed_primitive: Option<Value>,
    /// A function's creation realm when it differs from the VM's main realm (`FunctionRecord`
    /// keeps no realm of its own); `Some(Value::NULL)` is an explicit null realm.
    pub(super) function_realm: Option<Value>,
    pub(super) structured_serialization: StructuredSerialization,
    pub(super) structured_transfer_forbidden: bool,
    pub(super) module_bindings: Option<Box<Vec<(Atom, ProgramId, u16)>>>,
    pub(super) deferred_module: Option<Box<crate::ModuleSource>>,
    pub(super) stack_data: Option<Box<StackData>>,
    /// A global object's table of the values code read from it by name (`global_values`).
    pub(super) global_values: Option<Box<global_values::GlobalValues>>,
    /// General non-string, non-dense value-keyed properties.
    pub(super) value_keys: Option<Box<ValueKeyMap>>,
    /// The index keys its dense elements leave out (`Object::sparse`).
    pub(super) sparse: Option<Box<crate::heap::SparseElements>>,
    /// A metatable's hooks, as its first attachment derived them (`Vm::descriptor_hooks`).
    pub(super) descriptor_hooks: Option<DescriptorHooks>,
}

const _: () = assert!(std::mem::size_of::<RareExtras>() <= 160);

/// What a metatable's hook slots hold, for each attachment to read: fixed from its marking until a
/// write of a hook drops it (`Vm::note_meta_descriptor_write`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DescriptorHooks {
    /// The `__index` hook where it is a table, which becomes the prototype of each table the
    /// metatable is attached to.
    pub(crate) index_table: Option<Value>,
    /// The hooks present.
    pub(crate) hooks: crate::vm::HookSet,
}

/// How structured serialization treats an object (HTML [[Serializable]] and
/// [[Transferable]] host objects).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum StructuredSerialization {
    /// Serialized by its own properties or builtin data.
    #[default]
    Ordinary,
    /// Never serializable (host-marked uncloneable, or an external).
    Forbidden,
    /// Serializable only when listed for transfer (a MessagePort).
    TransferRequired,
}

/// The heap bytes of an arguments mapping: its boxed header plus out-of-line words.
fn mapping_heap_bytes(mapping: &BitSet) -> usize {
    let words = mapping.words().len();
    std::mem::size_of::<BitSet>()
        + if words > INLINE_WORDS {
            std::mem::size_of_val(mapping.words())
        } else {
            0
        }
}

impl RareExtras {
    pub(super) fn allocated_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.arguments_map.as_deref().map_or(0, mapping_heap_bytes)
            + self
                .sparse
                .as_ref()
                .map_or(0, |sparse| sparse.allocated_bytes())
            + self.module_bindings.as_deref().map_or(0, |bindings| {
                std::mem::size_of::<Vec<(Atom, ProgramId, u16)>>()
                    + bindings.capacity() * std::mem::size_of::<(Atom, ProgramId, u16)>()
            })
            + self.deferred_module.as_deref().map_or(0, |module| {
                std::mem::size_of::<crate::ModuleSource>()
                    + module.name.capacity()
                    + module.source.len()
                    + module
                        .original_bytes
                        .as_ref()
                        .map_or(0, |bytes| bytes.len())
            })
            + self.stack_data.as_deref().map_or(0, |data| {
                std::mem::size_of::<StackData>() + data.allocated_bytes()
            })
            + self.value_keys.as_ref().map_or(0, |map| {
                std::mem::size_of::<ValueKeyMap>() + map.allocated_bytes()
            })
    }
}

impl Object {
    /// The payload word that names an object's extras record: `EXTRAS_TAG` and the record's id.
    pub(super) fn tag_extras(record: ArenaId<ExtrasRecord>) -> u64 {
        EXTRAS_TAG | u64::from(record.raw())
    }

    /// The extras record the payload word names, when the object has extras.
    #[inline]
    pub(crate) fn extras_id(&self) -> Option<ArenaId<ExtrasRecord>> {
        if self.payload & EXTRAS_TAG_MASK != EXTRAS_TAG {
            return None;
        }
        ArenaId::from_raw(self.payload as u32)
    }
}

/// The heap references that are never a prototype: a symbol, an await state, a string, a Wasm
/// vector or an environment.
pub(super) fn unreachable_prototype(reference: HeapReference) -> u32 {
    match reference {
        HeapReference::SymbolRecord(_) => unreachable!("a symbol is never a prototype"),
        HeapReference::AwaitRecord(_) => unreachable!("an await state is never a prototype"),
        HeapReference::StringRecord(_) => unreachable!("a string is never a prototype"),
        HeapReference::V128Record(_) => unreachable!("a Wasm vector is never a prototype"),
        _ => unreachable!("an environment is never a prototype"),
    }
}
