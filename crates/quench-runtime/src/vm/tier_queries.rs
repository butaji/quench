//! The heap the tiers see (S1.4, private internals): a tier crate reads the heap only through these,
//! never through `Vm::heap` itself. `HeapReads` is a shared view that has no writer, so the heap's
//! representation stays the runtime's own; every write a tier makes is one of the named mutations
//! below, each the heap's own tracked write (its barrier, its shape and store-watch invalidation).


use super::Vm;
use crate::Value;
use crate::code_dependencies::{DependentCode, PrototypeChain, PublishedCode, SlotDependency};
use crate::heap::{EnvironmentRecord, Cell, FunctionRecord, Heap, Object, RootId, TableWords};
use crate::heap::mutation::WideView;
use crate::vm::engine_types::InstanceRecord;
use crate::vm::wtf16::JsString;
use std::rc::Rc;
use quench_edge::ShapeId;
use quench_rows::{Stamp, Stamps};

#[path = "tier_queries/heap_reads.rs"]
mod heap_reads;
pub use heap_reads::HeapReads;

#[path = "tier_queries/heap_writes.rs"]
mod heap_writes;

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
    #[inline]
    pub fn heap_reads(&self) -> HeapReads<'_> {
        HeapReads(&self.heap)
    }

    /// The VM's specializations (`Specializations`): its sites' registry and its quickened rows, which an edge
    /// borrows for one observation or install.
    pub fn specializations(&self) -> &std::cell::RefCell<super::specializations::Specializations> {
        &self.specializations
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
        let start = object.shape().raw();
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
    pub(in crate::vm) fn literal_slots(&self, shape: ShapeId, len: usize) -> usize {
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
    pub fn allocate_symbol(&mut self, description: Option<impl AsRef<str>>) -> Value {
        self.heap.alloc_symbol(description)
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
    pub fn add_property(&mut self, object: Value, value: Value, shape: ShapeId) {
        self.heap.property_add(object, value, shape)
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
        shape: ShapeId,
        slot: usize,
        writes: crate::typed_ir::Type,
    ) -> bool {
        self.heap.admit_slot_writes(shape, slot, writes)
    }

    /// The indexed store of the record object `value` (no array) as a loop region reads it in
    /// place: its first value and length. An encoded backing widens first; a double or empty store,
    /// or a non-object, has no such view.
    pub fn object_elements_view(&mut self, value: Value) -> Option<(*mut Value, usize)> {
        self.object_elements_admitted(value, false)?;
        self.heap.widen_array_elements(value);
        let elements = self.heap.object(value)?.elements(self.heap.extras_arena());
        let wide = elements.wide_values(self.heap.element_arena())?;
        Some((wide.as_ptr().cast_mut(), wide.len()))
    }

    /// The indexed store of the record object `value` as a loop region writes it, through the
    /// `WideView` of its edge (`visit` receives it, and it cannot outlive the call). Writes are
    /// admitted only where the replacements below its length replace an own data element and
    /// nothing else: its elements ordinary (`Object::holds_ordinary_elements`), no prototype's
    /// dependents, its backing owned alone and no prototype claiming an index.
    pub fn object_elements_store_view<R>(
        &mut self,
        value: Value,
        visit: impl FnOnce(WideView<'_>) -> R,
    ) -> Option<R> {
        self.object_elements_admitted(value, true)?;
        self.heap.widen_array_elements(value);
        // A Number store logs nothing.
        let mut edge = self.heap.object_store_mutation(value, Value::integer(0))?;
        let view = edge.ordinary_wide_view()?;
        Some(visit(view))
    }

    /// Whether the record object `value` has a non-empty, non-double indexed store that a read
    /// (or, when `written`, a store) may view in place.
    fn object_elements_admitted(&mut self, value: Value, written: bool) -> Option<()> {
        value.direct_object_index()?;
        if written && !self.prototypes_hold_no_index(value) {
            return None;
        }
        let elements = self.heap.object(value)?.elements(self.heap.extras_arena());
        let arena = self.heap.element_arena();
        (!elements.is_empty(arena) && !elements.is_double(arena)).then_some(())
    }

    /// Stores `value` at element `index` of the array `array` in place where its backing is its
    /// alone (`Heap::unlogged_array_store_unique`).
    #[inline(always)]
    pub fn unlogged_array_store_unique(
        &mut self,
        array: Value,
        index: usize,
        value: Value,
    ) -> Option<()> {
        self.heap.unlogged_array_store_unique(array, index, value)
    }

    /// The first element, length and capacity of the backing of `array` for an in-place loop
    /// store, where the backing is its alone (`Heap::unlogged_array_storage`).
    #[inline(always)]
    pub fn unlogged_array_storage(&mut self, array: Value) -> Option<(*mut Value, usize, usize)> {
        self.heap.unlogged_array_storage(array)
    }

    /// Makes room for one more element of `array` in its backing where the backing is its alone,
    /// returning the room (`Heap::unlogged_array_reserve_append`).
    #[inline(always)]
    pub fn unlogged_array_reserve_append(&mut self, array: Value) -> Option<usize> {
        self.heap.unlogged_array_reserve_append(array)
    }

    /// The extras and element arenas, to build an object's header (`Heap::arenas_mut`).
    #[inline(always)]
    pub fn arenas_mut(
        &mut self,
    ) -> (
        &mut crate::heap::extras_arena::ExtrasArena,
        &mut crate::heap::ElementArena,
    ) {
        self.heap.arenas_mut()
    }

    /// The constants of the array literal `start..start + count` of program `id`, as a new handle
    /// on the element arena (`Vm::const_array_elements`).
    pub fn program_const_array(
        &mut self,
        id: crate::vm::program_store::ProgramId,
        start: usize,
        count: usize,
    ) -> Option<crate::heap::ArrayElements> {
        self.const_array_elements(id, start, count)
    }

    /// A new array of record `prototype` holding `elements` (`Heap::alloc_fresh_array`).
    #[inline(always)]
    pub fn allocate_fresh_array(
        &mut self,
        prototype: Value,
        elements: crate::heap::ArrayElements,
    ) -> Value {
        self.heap.alloc_fresh_array(prototype, elements)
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

/// The facts a compiled unit records when it publishes (`Vm::fact_watch`): the heap's current generations, and nothing
/// else of the heap. Each recorded stamp retires the code when a tracked mutation changes its dependency.
pub struct FactWatch<'a> {
    heap: &'a mut Heap,
}

impl Vm {
    /// The fact subscriptions of a publication, beside the program store that publishes the code.
    #[inline(always)]
    pub fn fact_watch(&mut self) -> (FactWatch<'_>, &crate::vm::program_store::ProgramStore) {
        (
            FactWatch {
                heap: &mut self.heap,
            },
            &self.programs,
        )
    }
}

impl<'a> FactWatch<'a> {
    /// The stamp that observes a departure from `shape` (`Heap::record_shape`); `None` where the table holds no such shape.
    #[inline(always)]
    pub fn record_shape(&self, shape: ShapeId) -> Option<Stamp> {
        self.heap.record_shape(shape)
    }

    pub fn subscribe_shape(&mut self, shape: ShapeId, code: &Rc<dyn DependentCode>) -> bool {
        self.heap.subscribe_shape(shape, code)
    }
    /// The stamp of a slot's observation (`Heap::record_slot_observation`); `None` where it changed.
    #[inline(always)]
    pub fn record_slot_observation(&self, dependency: SlotDependency) -> Option<Stamp> {
        self.heap.record_slot_observation(dependency)
    }
    /// The stamps of the prototypes of `chain` (`Heap::record_prototype_chain`). Walking a chain may mark a prototype,
    /// so a publication records every chain before any other fact.
    #[inline(always)]
    pub fn record_prototype_chain(&mut self, chain: PrototypeChain) -> Stamps {
        self.heap.record_prototype_chain(chain)
    }
    /// Subscribes `code` to `stamps`, which the records above took: `code` retires when any of them changes, and is
    /// refused where one has moved on (`code_dependencies::subscribe_stamps`).
    #[inline(always)]
    pub fn subscribe_stamps(&self, stamps: &[Stamp], code: &Rc<dyn DependentCode>) -> bool {
        crate::code_dependencies::subscribe_stamps(stamps, code)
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
    /// A watch over `heap`, for the runtime's own publications.
    #[inline]
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn of(heap: &'a mut Heap) -> Self {
        Self { heap }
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
