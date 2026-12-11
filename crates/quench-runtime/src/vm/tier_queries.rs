//! The heap the tiers see (S1.4, private internals): a tier crate reads the heap only through these,
//! never through `Vm::heap` itself. `HeapReads` is a shared view that has no writer, so the heap's
//! representation stays the runtime's own; every write a tier makes is one of the named mutations
//! below, each the heap's own tracked write (its barrier, its shape and store-watch invalidation).

use super::Vm;
use crate::Value;
use crate::code_dependencies::{DependentCode, PrototypeChain, PublishedCode, SlotDependency};
use crate::heap::{
    ArrayObject, Cell, EnvironmentRecord, FunctionRecord, Heap, Object, RootId, TableWords,
};
use crate::vm::engine_types::InstanceRecord;
use crate::vm::wtf16::JsString;
use std::rc::Rc;

#[path = "tier_queries/heap_reads.rs"]
mod heap_reads;
pub use heap_reads::HeapReads;

impl Vm {
    /// The offset of the heap's property buffer word from the VM, which compiled code reads through
    /// the VM pointer it holds (`Heap::PROPERTY_BUFFER_OFFSET`).
    pub const PROPERTY_BUFFER_OFFSET: usize =
        std::mem::offset_of!(Vm, heap) + Heap::PROPERTY_BUFFER_OFFSET;

    /// Whether a collection is due (`Heap::should_collect`): an allocating tier helper leaves first,
    /// and the interpreter collects at the instruction.
    #[inline(always)]
    pub fn collection_due(&self) -> bool {
        self.heap.should_collect()
    }

    /// The function record of `value`, a closure, native or bound function (`Heap::function`): a tier
    /// reads a callee's kind, environment and program through it.
    #[inline(always)]
    pub fn function_record(&self, value: Value) -> Option<&FunctionRecord> {
        self.heap.function(value)
    }

    /// The heap as a tier reads it: queries only, no writer.
    #[inline(always)]
    pub fn heap_reads(&self) -> HeapReads<'_> {
        HeapReads(&self.heap)
    }
}

/// The heap writes a tier makes, each the heap's own tracked mutation.
impl Vm {
    /// The write barrier of `cell` before a tier's raw stores into it (`Heap::remember_cell`): the
    /// collector then rescans it.
    #[inline(always)]
    pub fn write_barrier(&mut self, cell: Value) {
        self.heap.remember_cell(cell)
    }

    /// `Heap::environment_slot_ordinary`: slot `slot` of `environment`, through a shared slot's owner.
    #[inline(always)]
    pub fn environment_slot_ordinary(&self, environment: Value, slot: usize) -> Option<Value> {
        self.heap.environment_slot_ordinary(environment, slot)
    }

    /// `Heap::store_environment_slot_ordinary`: the store to slot `slot` of `environment`, through a shared slot's owner.
    #[inline(always)]
    pub fn store_environment_slot_ordinary(
        &mut self,
        environment: Value,
        slot: usize,
        value: Value,
    ) -> bool {
        self.heap
            .store_environment_slot_ordinary(environment, slot, value)
    }

    /// `Heap::define_environment_slot_ordinary`.
    pub fn define_environment_slot_ordinary(
        &mut self,
        environment: Value,
        slot: usize,
        value: Value,
    ) -> bool {
        self.heap
            .define_environment_slot_ordinary(environment, slot, value)
    }

    /// A new object of record `object` (`Heap::alloc_object`).
    #[inline(always)]
    pub fn allocate_object(&mut self, object: Object) -> Value {
        self.heap.alloc_object(object)
    }

    /// A new receiver of template `object` for a construction whose body `constructor` runs
    /// first, with `new_target`, in the constructor's constant layout (`preshape_receiver`), as
    /// its [[Construct]] allocates it.
    #[inline]
    pub fn allocate_construct_receiver(
        &mut self,
        object: Object,
        constructor: Value,
        new_target: Value,
    ) -> Value {
        let start = object.shape();
        let this = self.heap.alloc_object(object);
        self.preshape_receiver(this, start, constructor, new_target);
        this
    }

    /// An object literal's ordinary object of `shape` holding `values`, with room for the adds
    /// its shape tree predicts (`literal_slots`, `Heap::alloc_literal_object`).
    #[inline]
    pub fn allocate_literal_object(
        &mut self,
        header: crate::heap::InlineObjectHeader,
        values: &[Value],
    ) -> Value {
        let slots = self.literal_slots(header.shape(), values.len());
        self.heap
            .alloc_literal_object(header, self.proto.object, values, slots)
    }

    /// The slots a literal of `shape` and `len` values reserves: the size its shape tree predicts
    /// objects of that shape grow to (`predicted_run_capacity`), as a moved run reserves it.
    #[inline]
    pub(in crate::vm) fn literal_slots(&self, shape: u32, len: usize) -> usize {
        self.predicted_run_capacity(shape, len)
    }

    /// A new heap string (`Heap::alloc_string`).
    #[inline(always)]
    pub fn allocate_string(&mut self, string: JsString) -> Value {
        self.heap.alloc_string(string)
    }

    /// A new object of a construct plan's `header` and `prototype` holding the first `len` of `values`
    /// (`Heap::alloc_planned_object`).
    #[inline(always)]
    pub fn allocate_planned_object<const N: usize>(
        &mut self,
        header: crate::heap::InlineObjectHeader,
        prototype: Value,
        values: &[Value; N],
        len: usize,
    ) -> Value {
        self.heap
            .alloc_planned_object(header, prototype, values, len)
    }

    /// Holds the roots `code` folded into its machine code until the code is dropped (`Heap::hold_folded_roots`).
    #[inline(always)]
    pub fn hold_folded_roots(&mut self, code: &std::rc::Rc<dyn crate::folded_roots::RootedCode>) {
        self.heap.hold_folded_roots(code)
    }

    /// A new iterator of record `iterator` (`Heap::alloc_iterator`).
    #[inline(always)]
    pub fn allocate_iterator(&mut self, iterator: crate::heap::IteratorRecord) -> Value {
        self.heap.alloc_iterator(iterator)
    }

    /// The record of the iterator `value`, for a library step that advances it (`Heap::iterator_mut`).
    #[inline(always)]
    pub fn iterator_mut(&mut self, value: Value) -> Option<&mut crate::heap::IteratorRecord> {
        self.heap.iterator_mut(value)
    }

    /// The cell of `value`, for a library layer (Intl, Temporal) that updates a cell kind it defines
    /// (`Heap::get_mut`). The tiers write through the named mutations above instead.
    #[inline(always)]
    pub fn library_cell_mut(&mut self, value: Value) -> Option<&mut Cell> {
        self.heap.get_mut(value)
    }

    /// A new string of `units` (`Heap::alloc_unit_run`).
    #[inline(always)]
    pub fn allocate_unit_run(&mut self, units: crate::vm::wtf16::Units<'_>) -> Value {
        self.heap.alloc_unit_run(units)
    }

    /// Charges a materialized text to the collector's pacing (`Heap::charge_materialized_text`).
    #[inline(always)]
    pub fn charge_materialized_text(&mut self) {
        self.heap.charge_materialized_text()
    }

    /// A new symbol (`Heap::alloc_symbol`).
    #[inline(always)]
    pub fn allocate_symbol(&mut self, symbol: crate::heap::SymbolData) -> Value {
        self.heap.alloc_symbol(symbol)
    }

    /// A new cell (`Heap::alloc`).
    #[inline(always)]
    pub fn allocate_cell(&mut self, cell: Cell) -> Value {
        self.heap.alloc(cell)
    }

    /// A root that keeps `value` alive across a tier's collection point (`Heap::root`).
    #[inline(always)]
    pub fn hold_root(&mut self, value: Value) -> RootId {
        self.heap.root(value)
    }

    /// Releases a root `hold_root` made (`Heap::release_root`).
    #[inline(always)]
    pub fn drop_root(&mut self, root: RootId) -> bool {
        self.heap.release_root(root)
    }

    /// Adds `value` as the next property of `object`, which moves to `shape` (`Heap::property_add`).
    #[inline(always)]
    pub fn add_property(&mut self, object: Value, value: Value, shape: u32) {
        self.heap.property_add(object, value, shape)
    }

    /// Stores `value` in property `slot` of `object` (`Heap::property_set`): the store's representation
    /// and watch invalidation are the heap's.
    #[inline(always)]
    pub fn store_property_slot(&mut self, object: Value, slot: usize, value: Value) {
        self.heap.property_set(object, slot, value)
    }

    /// Marks `prototype` as some object's prototype (`Heap::mark_prototype`): its writes then invalidate
    /// the facts proved over it.
    #[inline(always)]
    pub fn mark_prototype(&mut self, prototype: Value) {
        self.heap.mark_prototype(prototype)
    }

    /// Admits the writes of `shape`'s `slot` as `writes` (`Heap::admit_slot_writes`), before a tier
    /// stores raw words of that type.
    #[inline(always)]
    pub fn admit_slot_writes(
        &mut self,
        shape: u32,
        slot: usize,
        writes: crate::typed_ir::Type,
    ) -> bool {
        self.heap.admit_slot_writes(shape, slot, writes)
    }

    /// The indexed store of the record object `value` (no array) as a loop region's view holds
    /// it, its first value and length: read in place where `!written` (an encoded backing that is
    /// not double widens first); where `written`, only a store whose replacements below its length
    /// replace an own data element and nothing else: its elements ordinary
    /// (`Object::holds_ordinary_elements`), no prototype's dependents, its backing owned alone and
    /// no prototype claiming an index. `None` for any other value or an empty store.
    pub fn object_elements_view(
        &mut self,
        value: Value,
        written: bool,
    ) -> Option<(*mut Value, usize)> {
        value.direct_object_index()?;
        if written && !self.prototypes_hold_no_index(value) {
            return None;
        }
        let elements = self.heap.object(value)?.elements();
        if elements.is_empty() || elements.is_double() {
            return None;
        }
        self.heap.widen_array_elements(value);
        // A Number store logs nothing.
        let object = self.heap.object_store_mut(value, Value::integer(0))?;
        if !written {
            let wide = object.elements().wide_values()?;
            return Some((wide.as_ptr().cast_mut(), wide.len()));
        }
        if !object.holds_ordinary_elements() || object.was_used_as_prototype() {
            return None;
        }
        let elements = object.elements_mut();
        if elements.owner_count() != 1 {
            return None;
        }
        let elements = crate::vm::index::mutable_array_elements(elements);
        Some((elements.as_mut_ptr(), elements.len()))
    }

    /// The elements of the record array `value` for an in-place store of `stored`, unlogged
    /// (`Heap::record_array_store_mut_unlogged`).
    #[inline(always)]
    pub fn record_array_store_mut_unlogged(
        &mut self,
        value: Value,
        stored: Value,
    ) -> Option<&mut ArrayObject> {
        self.heap.record_array_store_mut_unlogged(value, stored)
    }

    /// Slot `slot` of `environment`, for a store (`Heap::environment_slot_mut`).
    #[inline(always)]
    pub fn environment_slot_mut(&mut self, environment: Value, slot: usize) -> Option<&mut Value> {
        self.heap.environment_slot_mut(environment, slot)
    }

    /// The instance record of the Wasm instance cell `record`, which compiled code enters.
    pub fn wasm_instance_record_mut(&mut self, record: Value) -> Option<&mut InstanceRecord> {
        match self.heap.get_mut(record) {
            Some(Cell::WasmInstance(record)) => Some(record),
            _ => None,
        }
    }

    /// The area compiled Wasm code addresses for the binding `binding`: a global's bits or a table's words.
    pub fn wasm_binding_area(&mut self, binding: Value) -> Option<WasmBindingArea> {
        match self.heap.get_mut(binding) {
            Some(Cell::WasmGlobal { bits, .. }) => Some(WasmBindingArea::Global(bits as *mut u64)),
            Some(Cell::WasmTable { elements, .. }) => {
                Some(WasmBindingArea::Table(elements.words() as *const TableWords))
            }
            _ => None,
        }
    }
}

/// Where compiled Wasm code reads and writes a binding (`Vm::wasm_binding_area`).
pub enum WasmBindingArea {
    /// A global's value bits.
    Global(*mut u64),
    /// A table's words.
    Table(*const TableWords),
}

/// More heap writes a tier makes, each the heap's own tracked mutation.
impl Vm {
    /// The storage span and logical origin of the array `base` (`Heap::array_storage_span`).
    #[inline(always)]
    pub fn array_storage_span(
        &mut self,
        base: Value,
    ) -> Option<(std::ptr::NonNull<Value>, usize, usize, i64)> {
        self.heap.array_storage_span(base)
    }
    /// Whether `base` is an ordinary-elements array whose prototype chain holds no index,
    /// permitting direct unlogged writes of immediate values into holes.
    #[inline]
    pub fn array_holes_writable(&self, base: Value) -> bool {
        self.heap.record_array(base).is_some_and(|object| {
            object.holds_ordinary_elements() && self.link_chain_holds_no_index(object.proto_link())
        })
    }
    /// The raw double words and logical origin of the array `base` (`Heap::array_double_span`),
    /// which a loop kernel reads and writes as f64 elements.
    #[inline(always)]
    pub fn array_double_span(
        &mut self,
        base: Value,
    ) -> Option<(std::ptr::NonNull<u64>, usize, usize, i64)> {
        self.heap.array_double_span(base)
    }
    /// Widens the elements of the array `base` to tagged values (`Heap::widen_array_elements`).
    #[inline(always)]
    pub fn widen_array_elements(&mut self, base: Value) {
        self.heap.widen_array_elements(base)
    }
    /// Proves the storage of the array `base` in `register` (`Heap::prove_array_storage`).
    #[inline(always)]
    pub fn prove_array_storage(
        &mut self,
        proofs: &mut crate::heap::ArrayStorageProofs,
        register: u16,
        base: Value,
    ) -> bool {
        self.heap.prove_array_storage(proofs, register, base)
    }
    /// Moves the inline properties of `object` to its spilled storage (`Heap::spill_inline_properties`).
    #[inline(always)]
    pub fn spill_inline_properties(&mut self, object: Value) {
        self.heap.spill_inline_properties(object)
    }
    /// A new v128 cell (`Heap::alloc_v128`).
    #[inline(always)]
    pub fn allocate_v128(&mut self, bytes: [u8; crate::wasm::V128_BYTES]) -> Value {
        self.heap.alloc_v128(bytes)
    }
    /// A new array of record `object` (`Heap::alloc_array`).
    #[inline(always)]
    pub fn allocate_array(&mut self, object: ArrayObject) -> Value {
        self.heap.alloc_array(object)
    }
    /// A new environment and its slots' storage (`Heap::alloc_environment`).
    #[inline(always)]
    pub fn allocate_environment(
        &mut self,
        parent: Value,
        function: u32,
        slots: crate::heap::EnvironmentSlots,
        scope: crate::heap::EnvironmentScopeRef,
    ) -> (Value, *const crate::heap::EnvironmentSlots) {
        self.heap.alloc_environment(parent, function, slots, scope)
    }
    /// A new object of a construct plan's inline layout (`Heap::alloc_planned_inline`).
    #[inline(always)]
    pub fn allocate_planned_inline(
        &mut self,
        header: crate::heap::InlineObjectHeader,
        prototype: Value,
        inline: [Value; crate::value_vec::INLINE_PROPERTY_COUNT],
        len: usize,
    ) -> Value {
        self.heap
            .alloc_planned_inline(header, prototype, inline, len)
    }
    /// `allocate_planned_inline` where the nursery has room, else none (`Heap::alloc_planned_inline_quick`).
    #[inline(always)]
    pub fn allocate_planned_inline_quick(
        &mut self,
        header: crate::heap::InlineObjectHeader,
        inline: [Value; crate::value_vec::INLINE_PROPERTY_COUNT],
        len: usize,
    ) -> Option<Value> {
        self.heap.alloc_planned_inline_quick(header, inline, len)
    }
    /// The record of the environment `value`, for a store (`Heap::environment_mut`).
    #[inline(always)]
    pub fn environment_mut(&mut self, value: Value) -> Option<&mut EnvironmentRecord> {
        self.heap.environment_mut(value)
    }
    /// The record of the object `value`, for a store (`Heap::object_mut`).
    #[inline(always)]
    pub fn object_mut(&mut self, value: Value) -> Option<&mut Object> {
        self.heap.object_mut(value)
    }
    /// The record of the object `value`, for a store of `stored` (`Heap::object_store_mut`).
    #[inline(always)]
    pub fn object_store_mut(&mut self, value: Value, stored: Value) -> Option<&mut Object> {
        self.heap.object_store_mut(value, stored)
    }
    /// Charges `bytes` of payload growth to the collector's pacing (`Heap::charge_payload_growth`).
    #[inline(always)]
    pub fn charge_payload_growth(&mut self, bytes: usize) {
        self.heap.charge_payload_growth(bytes)
    }
    /// Whether array runs stay narrow (`Heap::set_narrow_runs`).
    #[inline(always)]
    pub fn set_narrow_runs(&mut self, narrow: bool) {
        self.heap.set_narrow_runs(narrow)
    }
    /// Visits every Wasm table's elements for a store (`Heap::for_each_wasm_table_mut`).
    #[inline(always)]
    pub fn for_each_wasm_table_mut(
        &mut self,
        visit: impl FnMut(&mut crate::heap::WasmTableElements),
    ) {
        self.heap.for_each_wasm_table_mut(visit)
    }
}

/// The fact subscriptions a compiled unit takes when it publishes (`Vm::fact_watch`): the heap's reader
/// tables and the method atoms' readers, and nothing else of the heap. A tier subscribes its code through
/// these methods; each fact it names retires the code when a tracked mutation changes it.
pub struct FactWatch<'a> {
    heap: &'a mut Heap,
    readers: &'a mut crate::code_dependencies::CodeReaders,
}

impl Vm {
    /// The fact subscriptions of a publication, beside the program store that publishes the code.
    #[inline(always)]
    pub fn fact_watch(&mut self) -> (FactWatch<'_>, &crate::vm::program_store::ProgramStore) {
        (
            FactWatch {
                heap: &mut self.heap,
                readers: self.method.cache_atoms.readers(),
            },
            &self.programs,
        )
    }
}

impl<'a> FactWatch<'a> {
    /// Retires `code` when a shape departs (`Heap::subscribe_shape`); `false` where the table is full.
    #[inline(always)]
    pub fn subscribe_shape(&mut self, shape: u32, code: &Rc<dyn DependentCode>) -> bool {
        self.heap.subscribe_shape(shape, code)
    }
    /// Retires `code` when a slot's observation changes (`Heap::subscribe_slot_observation`).
    #[inline(always)]
    pub fn subscribe_slot_observation(
        &mut self,
        dependency: SlotDependency,
        code: &Rc<dyn DependentCode>,
    ) -> bool {
        self.heap.subscribe_slot_observation(dependency, code)
    }
    /// Retires `code` when a prototype of `chain` changes (`Heap::subscribe_prototype_chain`).
    #[inline(always)]
    pub fn subscribe_prototype_chain(
        &mut self,
        chain: PrototypeChain,
        code: &Rc<dyn DependentCode>,
    ) -> bool {
        self.heap.subscribe_prototype_chain(chain, code)
    }
    /// Retires `code` when a method cache names `atom` (`CodeReaders::subscribe`).
    #[inline(always)]
    pub fn subscribe_atom(&mut self, atom: u32, code: &Rc<dyn DependentCode>) -> bool {
        self.readers.subscribe(atom, code)
    }
    /// Keeps the heap identities `code` embeds alive until it retires (`PublishedCode::hold_roots`).
    #[inline(always)]
    pub fn hold_roots<T: 'static>(
        &mut self,
        code: &Rc<PublishedCode<T>>,
        roots: crate::folded_roots::FoldedRoots,
    ) {
        code.hold_roots(roots, self.heap)
    }
    /// A watch over `heap` and `readers`, for the runtime's own publications.
    #[inline(always)]
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn of(
        heap: &'a mut Heap,
        readers: &'a mut crate::code_dependencies::CodeReaders,
    ) -> Self {
        Self { heap, readers }
    }
}

/// The `len` field values of a planned object, each `field(index)`, in a fixed array of `N` with
/// the rest undefined (`Vm::allocate_planned_object`): a loop the caller inlines, not a closure
/// call per slot.
#[inline(always)]
pub fn planned_fields<const N: usize>(len: usize, field: impl Fn(usize) -> Value) -> [Value; N] {
    let mut values = [Value::UNDEFINED; N];
    for (index, value) in values.iter_mut().enumerate().take(len) {
        *value = field(index);
    }
    values
}
