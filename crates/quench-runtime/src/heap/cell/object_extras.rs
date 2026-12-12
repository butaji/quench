//! Object extras: the cold fields of an object, and its exotic, branded and host state.

use super::*;
use crate::bitset::{BitSet, INLINE_WORDS};

/// A prototype starts in setup mode; named native-info lookup makes its
/// accessor layout observable through getter-free diagnostic reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PrototypeLookupState {
    #[default]
    Ordinary,
    Setup,
    Ready,
}

/// An object's extras. The head native code reads comes first (`staged::object_extras`), and `Deref`
/// forwards its fields, so `extras.arena_start` and the rest read as before.
#[derive(Clone, Debug, Default)]
#[repr(C)]
pub(super) struct ObjectExtras {
    pub(super) head: ObjectExtrasHead<DisplacedInline, super::super::ArrayElements>,
    pub(super) prototype_lookup: PrototypeLookupState,
    /// Marked true when this object is attached as another object's meta-descriptor.
    pub(super) is_meta_descriptor: bool,
    /// Per-instance meta-behavior descriptor object: every Lua table under a metatable holds one,
    /// so it sits here rather than in `RareExtras`, whose box would cost each such table hundreds
    /// of bytes.
    pub(super) meta_descriptor: Option<Value>,
    /// A prototype's subject in its heap's dependency table, which its layout and element
    /// changes retire (`Object::note_prototype_layout_change`).
    pub(super) watch: super::super::dependencies::Watch,
    /// What few objects carry (`RareExtras`), behind one more pointer: most extras belong to
    /// arrays with named properties (typescript-lib's NodeArrays with `pos` and `end`), which
    /// carry none of it, and the whole set inline made each such array's extras 368 bytes.
    pub(super) rare: Option<Box<RareExtras>>,
}

impl std::ops::Deref for ObjectExtras {
    type Target = ObjectExtrasHead<DisplacedInline, super::super::ArrayElements>;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.head
    }
}

impl std::ops::DerefMut for ObjectExtras {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.head
    }
}

/// The extras of exotic, branded, host and module objects (`ObjectExtras::rare`).
#[derive(Clone, Debug, Default)]
pub(super) struct RareExtras {
    /// An arguments object's mapping of its first arguments to parameters: argument `i` aliases
    /// parameter `i` while bit `i` is set (a deletion clears it); bits past the set are unmapped.
    pub(super) arguments_map: Option<BitSet>,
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
    pub(super) module_bindings: Vec<(Atom, ProgramId, u16)>,
    pub(super) deferred_module: Option<crate::ModuleSource>,
    pub(super) stack_data: Option<StackData>,
    /// A global object's table of the values code read from it by name (`global_values`).
    pub(super) global_values: Option<Box<global_values::GlobalValues>>,
    /// General non-string, non-dense value-keyed properties.
    pub(super) value_keys: Option<Box<ValueKeyMap>>,
    /// The index keys its dense elements leave out (`Object::sparse`).
    pub(super) sparse: Option<Box<crate::heap::SparseElements>>,
    /// A metatable's hooks, as its first attachment derived them (`Vm::descriptor_hooks`).
    pub(super) descriptor_hooks: Option<DescriptorHooks>,
}

/// What a metatable's `__index` and `__newindex` slots hold, for each attachment to read: fixed
/// from its marking until a write of either hook drops it (`Vm::note_meta_descriptor_write`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DescriptorHooks {
    /// The `__index` hook where it is a table, which becomes the prototype of each table the
    /// metatable is attached to.
    pub(crate) index_table: Option<Value>,
    /// Whether a `__newindex` hook is present.
    pub(crate) has_newindex: bool,
}

impl ObjectExtras {
    #[inline]
    pub(super) fn rare(&self) -> Option<&RareExtras> {
        self.rare.as_deref()
    }

    #[inline]
    pub(super) fn rare_mut_existing(&mut self) -> Option<&mut RareExtras> {
        self.rare.as_deref_mut()
    }

    #[inline]
    pub(super) fn rare_mut(&mut self) -> &mut RareExtras {
        self.rare.get_or_insert_with(Box::default)
    }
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

impl ObjectExtras {
    #[inline]
    pub(super) fn allocated_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.rare().map_or(0, RareExtras::allocated_bytes)
    }
}

/// The heap bytes of an arguments mapping: its words, which exist on the heap only once they
/// outgrow the set's inline words.
fn mapping_heap_bytes(mapping: &BitSet) -> usize {
    let words = mapping.words().len();
    if words > INLINE_WORDS {
        std::mem::size_of_val(mapping.words())
    } else {
        0
    }
}

impl RareExtras {
    pub(super) fn allocated_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.arguments_map.as_ref().map_or(0, mapping_heap_bytes)
            + self
                .sparse
                .as_ref()
                .map_or(0, |sparse| sparse.allocated_bytes())
            + self.module_bindings.capacity() * std::mem::size_of::<(Atom, ProgramId, u16)>()
            + self.deferred_module.as_ref().map_or(0, |module| {
                module.name.capacity()
                    + module.source.len()
                    + module
                        .original_bytes
                        .as_ref()
                        .map_or(0, |bytes| bytes.len())
            })
            + self
                .stack_data
                .as_ref()
                .map_or(0, StackData::allocated_bytes)
            + self.value_keys.as_ref().map_or(0, |map| {
                std::mem::size_of::<ValueKeyMap>() + map.allocated_bytes()
            })
    }
}

impl Object {
    pub(super) fn tag_extras(extras: Box<ObjectExtras>) -> u64 {
        let address = Box::into_raw(extras) as usize as u64;
        assert_eq!(
            address & EXTRAS_TAG_MASK,
            0,
            "object extras outside 48-bit space"
        );
        EXTRAS_TAG | address
    }

    #[inline]
    pub(super) fn extras_pointer(&self) -> Option<*mut ObjectExtras> {
        let word = self.payload;
        (word & EXTRAS_TAG_MASK == EXTRAS_TAG)
            .then_some((word & !EXTRAS_TAG_MASK) as usize as *mut ObjectExtras)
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
