use super::*;

/// The interpreter's frame: the live register file and the accumulator view a producer
/// carries. `ACC` names the record's accumulator field (`read`).
pub(crate) struct LaneFrame<const ACC: u8> {
    pub(super) registers: Registers,
    pub(super) view: Carried,
    /// The register the carried accumulator stands for (the record's field B where `ACC` is
    /// `ACC_B`, `row_frame`); `NO_ACCUMULATOR` elsewhere. A row reads the accumulator only for
    /// this register: another operand it reads (an array literal's element beside its array)
    /// is the file's, which every producer writes.
    pub(super) accumulated: u16,
    /// The activation's `this` (`LaneContext::this`): `Value::DELETED` where the lane does
    /// not hold it.
    pub(super) this: Value,
    /// Whether the row trusts the activation's `this` as a direct object (`trusted_this_rows`,
    /// `dispatch_fast::note_lane_this`): the lane checked it once where it bound it, so a read through
    /// `this` takes its record with no tag test.
    pub(super) trust_this: bool,
    /// The activation's local slots and their count, for a staged local operation.
    pub(super) locals: Option<(*mut Value, usize)>,
    /// The lane context and what it makes, for a staged allocation or deletion row.
    pub(super) host: Option<LaneHost>,
    /// The capture stores of the running lane, for a staged capture store.
    pub(super) captures: Option<CaptureStores>,
    /// The running lane's steady decisions, for a staged comparison jump.
    pub(super) decisions: Option<Decisions>,
    /// The slots the running function's captures read from (`capture_reads`), for a staged capture read.
    pub(super) capture_slots: Option<*const usize>,
    /// The heap whose records a row reads in place (`Frame::heap_records`), where the row is one
    /// that does (`Decoder::Names`).
    pub(super) heap: Option<*const Vm>,
    /// The running frame's `this` where the lane's context word does not hold it (`this_in_lane`),
    /// read only by a row that asks for `this`.
    pub(super) frame_this: Option<(*mut (), unsafe fn(*mut ()) -> Option<Value>)>,
    /// The running function's `arguments` count in a local slot (`arguments_count`), read only
    /// by the row that asks for it.
    pub(super) arguments: Option<(*mut (), unsafe fn(*mut (), u16) -> Option<Value>)>,
    /// The running activation's kept `arguments` binding, read only by a local read of that slot
    /// (`FLAG_KEPT_MARKER`, `FLAG_KEPT_OBJECT`): the lane context and `kept_arguments_binding`, which
    /// answers the binding's marker or its object (`Frame::arguments_binding`).
    pub(super) kept_binding: Option<(*mut (), unsafe fn(*mut (), Registers, u16) -> Option<Value>)>,
    /// The register a keeping activation's kept values follow its registers from (`ArgumentGet`'s
    /// record `c`, the running function's register count), read by `Frame::argument`.
    pub(super) kept: u16,
    /// The window scope of a row whose names resolve through its scope (`ScopeReads`), where the row is one.
    pub(super) scope: Option<ScopeReads>,
    /// The running frame's captured environment, for a staged environment row (`Decoder::Names`).
    pub(super) environment: Option<EnvironmentReads>,
    /// The global object's own data field a global-name store writes through the record's hint,
    /// where the row is a `StoreName` (`global_name_store`).
    pub(super) global_store: Option<GlobalStore>,
    /// The lane's pure binary operation (`binary_values`), which answers a `Binary` or an
    /// `Equality` call-out a row makes where its words do not decide it (`vm_step`).
    pub(super) binary: Option<(*mut (), unsafe fn(*mut (), u32, Value, Value) -> Option<Value>)>,
    /// The lane's pure unary operation (`unary_values`), which answers a `Unary` call-out a generic
    /// row makes where its words do not decide it (a template part's ToString of a Number).
    pub(super) unary: Option<unsafe fn(*mut (), u32, Value) -> Option<Value>>,
    /// The lane context and the fast answers of an iteration or for-in call-out (`fast_names_step`), for
    /// the row that makes one (`Decoder::Names`).
    pub(super) names: Option<(*mut (), NamesStep)>,
    /// The lane context a Wasm GC value row's call-out runs in (`wasm_gc_in_lane`), and the record an
    /// indirect target's reference call is at (two records on: the receiver's constant, then the call),
    /// where the row is one.
    pub(super) gc_values: Option<(*mut (), super::super::Ip, GcValueStep)>,
    /// The environment clone a `CloneEnv` row makes (`clone_environment_of`).
    pub(super) clones: Option<EnvironmentClones>,
    /// The iterator cleanup stack an `IteratorCleanupPush`/`Pop` row keeps (`iterator_push_in_lane`).
    pub(super) cleanups: Option<IteratorCleanups>,
    /// The string-case index a `StringCaseIndex` row answers (`case_index_in_lane`).
    pub(super) string_cases: Option<StringCases>,
    /// The running function, which a `LoadCallee` row reads (`running_callee`), where the row is one.
    pub(super) callee: Option<(*mut (), unsafe fn(*mut ()) -> Option<Value>)>,
    /// The lane context and the VM's Wasm global load and store, for a staged instance-state row
    /// (`Decoder::WasmState`).
    pub(super) globals: Option<WasmGlobals>,
    /// The function's linear memory a direct access row addresses (`Decoder::WasmMemory`): the base
    /// and length the view resolved (`MemoryView::extent`).
    pub(super) memory: Option<(*mut u8, usize)>,
    /// The lane context's resolver of a Wasm memory value, for a generic memory row that names its
    /// memory by register (`Frame::wasm_memory`), where the row is one (`Decoder::WasmMemory`).
    pub(super) memories: Option<WasmMemories>,
    /// The proof span of the array a proved element row (`FLAG_SET`) reads or stores through, with the
    /// lane context it proves in (`proof_span`).
    pub(super) element_span: Option<(*mut u8, ElementSpan)>,
    /// The lane context's vector heap callbacks, for a SIMD row (`Decoder::WasmVector`).
    pub(super) vectors: Option<WasmVectors>,
    /// The constants, local slots and outer captures the staged row's operands name.
    pub(super) reads: Reads,
    /// The window of an environment activation's run, where a window record reads its locals
    /// (`FLAG_WINDOW`): the register at its base, whose locals follow its environment and slots
    /// words (`WINDOW_LOCALS`). `None` in a frame's run.
    pub(super) window: Option<*mut Value>,
    /// The plan of the named read the frame runs, as its record holds it (`RecordPlan`).
    pub(super) plan: Option<RecordPlan>,
    /// The call record a call row runs (`LaneCall`), for the frame's call hooks.
    pub(super) call: Option<LaneCall>,
    /// The object a `GetField` of a local slot reads, where the local holds a plain value
    /// (`plain_local_operand`); `PropertyFrame::local_base` answers it. `None` otherwise.
    pub(super) local_object: Option<u64>,
    /// The VM's element steps an element row's host path runs at its site, where the row is one
    /// that accesses an element (`ElementFrame::index_set_host`, `PropertyFrame::index_get_host`).
    pub(super) elements: Option<ElementSteps>,
    /// The VM's geometry and length reads a host read row runs (`GeometrySteps`), where the row is
    /// one that reads a view's geometry or a length (`TYPED_LENGTH_SITE`, `GEOMETRY_SITE`).
    pub(super) geometry: Option<GeometrySteps>,
    /// The VM's stores and adds a named store row joins to, for a store record (`FieldStores`).
    pub(super) stores: Option<FieldStores>,
    /// The form hint the VM's own-field store left for the store record, which the row writes to
    /// the record once the store completes (`PropertyFrame::field_store_host`).
    pub(super) stored: Option<quench_runtime::vm::FieldCache>,
    /// The element kind a typed element row (`TYPED_KIND_SITES`) observed, and the typed array record
    /// pages the view proof reads (`Heap::typed_view_directory`); none elsewhere.
    pub(super) typed: Option<(quench_runtime::staged::typed_elements::NativeKind, (*const usize, usize))>,
    /// The VM's Math calls, for a Math row (`PropertyFrame::math_call`); none elsewhere.
    pub(super) math: Option<MathCalls>,
    /// The VM's entry lookups the running lane makes at the row's site, for a row whose plan takes
    /// one (`PropertyFrame::field_entry`); none elsewhere.
    pub(super) entries: Option<EntryReads>,
    /// The lane context and the completion a raw `WasmReturn64` row hands its returned word
    /// (`lane_complete_wasm_activation`), where the row is one (`returns_raw_row`). `None` otherwise.
    pub(super) wasm_return: Option<(*mut (), unsafe fn(*mut (), Value) -> Option<Resumed>)>,
    /// The lane context and the leaf form of a `Return` record (`return_form`), where the row is one:
    /// its completion in the lane is `Frame::ret`. `None` otherwise.
    pub(super) returns: Option<(*mut LaneContext, u8)>,
    /// The row's double result keeps its double bits, not an int32 canonical form: set for a fused
    /// record's raw producer (its `mode` raw mask: `raw_bit(0)` for `A`, or a last link with `MODE_RAW_OUT`),
    /// whose one reader is the next Number row. A NaN still canonicalizes (`write`).
    pub(super) raw_result: bool,
    /// Every register operand the record reads is an int32 its view proved (`slot_kinds`): read
    /// untested.
    pub(super) operands_int: bool,
    /// How the running activation suspends in place, for a staged suspension row.
    pub(super) suspends: Option<LaneSuspends>,
    /// The activation entries of the running lane context, for a staged prologue row (`PrologueFrame`);
    /// none elsewhere.
    pub(super) entry: Option<EntryHost>,
}

/// The VM's entry lookups of the running lane at the row's site `ip`, erased of its host so the
/// frame names no `H`: `field_entry` makes the one `kind` names. Runs no guest code.
#[derive(Clone, Copy)]
pub(super) struct EntryReads {
    pub(super) context: *mut (),
    pub(super) site: Ip,
}

impl EntryReads {
    /// The entry lookups of the running lane's `cx` at the row's site `ip`.
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext, ip: Ip) -> Self {
        Self { context: cx.cast(), site: ip }
    }
}

/// The element steps of the running lane, erased of its host so the frame names no `H`: the
/// read and the store an element row's host path makes at its site `ip` (`row_index_read`,
/// `row_index_write`). Neither runs guest code; a refusal leaves to the row's miss.
#[derive(Clone, Copy)]
pub(super) struct ElementSteps {
    pub(super) context: *mut (),
    pub(super) site: Ip,
    pub(super) read: fn(*mut (), Ip, Value, Value) -> Option<Value>,
    pub(super) write: fn(*mut (), Ip, Value, Value, Value) -> bool,
}

impl ElementSteps {
    /// The element steps of the running lane's `cx` at the row's site `ip`.
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext, ip: Ip) -> Self {
        Self { context: cx.cast(), site: ip, read: row_index_read, write: row_index_write }
    }
}

/// The VM's geometry and length reads of the running lane, erased of its host so the frame names
/// no `H`: the intrinsic geometry getter of a name on a receiver (`geometry_read_in_lane`), and the
/// `length` of a receiver that is no array or string (`length_read`). Neither runs guest code; a
/// refusal leaves to the row's miss.
#[derive(Clone, Copy)]
pub(super) struct GeometrySteps {
    pub(super) context: *mut (),
    pub(super) geometry: fn(*mut (), Value, u32) -> Option<Value>,
    pub(super) length: fn(*mut (), Value) -> Option<Value>,
}

impl GeometrySteps {
    /// The geometry steps of the running lane's `cx`.
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext) -> Self {
        Self { context: cx.cast(),
            geometry: |context, base, atom| geometry_read_in_lane(unsafe { vm(context.cast::<LaneContext>()) }, base, atom),
            length: |context, base| length_read(unsafe { vm(context.cast::<LaneContext>()) }, base) }
    }
}

/// The proof span of an array a proved element row names (`dispatch_fast::proof_span`): the lane
/// context's bytes, the base register, its value, and whether a store writes it.
pub(super) type ElementSpan = unsafe fn(*mut u8, u16, Value, bool) -> Option<(std::ptr::NonNull<Value>, usize)>;

/// The lane context's resolver of a Wasm memory value for a generic memory row: the bytes of the
/// memory the value names, and whether its index is an i64 (`wasm_memory_of`).
#[derive(Clone, Copy)]
pub(super) struct WasmMemories {
    pub(super) context: *mut (),
    pub(super) resolve: unsafe fn(*mut (), Value) -> Option<(*mut u8, usize, bool)>,
    /// The page size (log2) of the memory a value names (`wasm_memory_page_bits_of`), which only a
    /// `memory.size` row reads.
    pub(super) page_bits: unsafe fn(*mut (), Value) -> Option<u32>,
}

/// `WasmMemories::resolve`: the bytes of the Wasm memory `value` names, as `direct_memory` gives
/// them, and whether its index type is i64. `None` where the memory is not addressed directly.
///
/// # Safety
/// `context` is the running lane's context.
pub(super) unsafe fn wasm_memory_of(context: *mut (), value: Value) -> Option<(*mut u8, usize, bool)> {
    let vm = unsafe { vm(context.cast::<LaneContext>()) };
    let (bytes, length) = direct_memory(vm, value)?;
    let wide = vm.wasm_memory_index_type(value).ok()? == quench_runtime::WasmType::I64;
    Some((bytes, length, wide))
}

/// The page size (log2) of the Wasm memory `value` names (`Vm::wasm_memory_page_bits`).
///
/// # Safety
/// `context` is the running lane's context.
pub(super) unsafe fn wasm_memory_page_bits_of(context: *mut (), value: Value) -> Option<u32> {
    unsafe { vm(context.cast::<LaneContext>()) }.wasm_memory_page_bits(value)
}

/// A Wasm GC value row's step over the lane context and register file (`wasm_gc_in_lane`), one per
/// opcode.
pub(super) type GcValueStep = unsafe fn(*mut LaneContext, Registers, WideInstruction, super::super::Ip) -> Option<Value>;

/// The lane context's Wasm global rules for a staged instance-state row: the VM's load of the
/// global bound in a binding and its store (`wasm_global_load`, `wasm_global_store`).
#[derive(Clone, Copy)]
pub(super) struct WasmGlobals {
    pub(super) context: *mut (),
    pub(super) load: unsafe fn(*mut (), Value) -> Option<Value>,
    pub(super) store: unsafe fn(*mut (), Value, Value) -> bool,
    /// The running instance's slot a `WasmInstanceBinding` row reads (`wasm_instance_slot`).
    pub(super) instance_slot: unsafe fn(*mut (), u32) -> Option<Value>,
}

/// The lane context's heap callbacks for the vector rows (`Decoder::WasmVector`): the 16 bytes of a
/// vector cell, and a fresh vector cell of given bytes.
#[derive(Clone, Copy)]
pub(super) struct WasmVectors {
    pub(super) context: *mut (),
    pub(super) read: unsafe fn(*mut (), Value) -> Option<[u8; 16]>,
    pub(super) alloc: unsafe fn(*mut (), [u8; 16]) -> Option<Value>,
}

/// The running frame's captured environment for a staged environment row: the storage of its
/// slots, which `read` finds for a read and `write` for a store (it takes the environment's barrier).
#[derive(Clone, Copy)]
pub(super) struct EnvironmentReads {
    pub(super) context: *mut (),
    pub(super) read: unsafe fn(*mut ()) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots>,
    pub(super) write: unsafe fn(*mut (), u16) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots>,
    /// The value of one slot where `read` declines the whole storage (`environment_slot_read`): a
    /// function that captures selectively reads each slot its environment holds.
    pub(super) slot_read: unsafe fn(*mut (), u16) -> Option<Value>,
    /// The store of one slot where `write` declines the whole storage (`environment_slot_write`).
    pub(super) slot_write: unsafe fn(*mut (), u16, Value) -> bool,
}

/// The lane context's iterator cleanup stack for an `IteratorCleanupPush`/`Pop` row (`iterator_push_in_lane`,
/// `iterator_pop_in_lane`), erased of its host so the frame names no `H`.
#[derive(Clone, Copy)]
pub(super) struct IteratorCleanups {
    pub(super) context: *mut (),
    pub(super) push: unsafe fn(*mut (), Register, Register),
    pub(super) pop: unsafe fn(*mut ()) -> bool,
}

/// A row's global-name store: the lane context and the record's own hint, which the store
/// writes through (`global_name_store`).
#[derive(Clone, Copy)]
pub(super) struct GlobalStore {
    pub(super) cx: *mut (),
    pub(super) hint: quench_runtime::vm::FieldCache,
    pub(super) store: unsafe fn(*mut (), quench_runtime::vm::FieldCache, u32, Value) -> bool,
}


/// The ops of an own-slot plan (`RecordPlan::own`): the layout guard and the slot load.
pub(super) const OWN_PLAN_OPS: usize = 2;

/// A named read's plan as a lane record holds it: the ops the record's own-field hint proves
/// (`staged::ic`), over the object record table the lane bound. The generated row reads it as a
/// specializer reads the plan its site proved (`PlanSource`), so the record's quickened state is
/// data the one staged row runs, not a handler written for it.
#[derive(Clone, Copy)]
pub(crate) struct RecordPlan {
    pub(super) ops: [quench_runtime::staged::ic::IcOp<'static>; 2],
    /// How many of `ops` the plan runs.
    pub(super) len: usize,
    pub(super) records: u64,
    /// The heap whose arrays, functions and ordinary builtins a plan any receiver runs
    /// (`IcOp::Held`) finds the object part of (`Heap::held_other_receiver`); `None` where the
    /// plan runs over direct objects alone.
    pub(super) other: Option<*const Vm>,
    /// Whether the plan starts from the receiver's word rather than its object record
    /// (`IcOp::HeldString`).
    pub(super) word: bool,
    /// The store the record's hint proves (`StorePlan::Layout`), or the add it proves
    /// (`StorePlan::Add`); `None` for a read's plan.
    pub(super) store: Option<quench_runtime::staged::property::StorePlan<'static>>,
    /// Whether the plan's receivers are mostly functions (`own_other`): their object part is
    /// found inline, before any other family.
    pub(super) functions: bool,
    /// A nested read `a.b.c` of two own hops (`FieldPlan::Chain`): each hop's layout, slot and the storage
    /// form its site fixed, the first from the record's hint and the second from its site's entry, and the
    /// base the first reads (`PropertyFrame::nested_base`). `None` for every other plan.
    pub(super) nested: Option<([(quench_runtime::staged::ic::IcOp<'static>, u16, Form); 2], quench_runtime::bytecode::FieldBase)>,
    /// A read the frame's host answers (`FieldPlan::Geometry`, `FieldPlan::Length`), which addresses
    /// no record: the receiver's word is its operand. `None` for every other plan.
    pub(super) host: Option<quench_runtime::staged::property::FieldPlan<'static>>,
    /// The VM's entry lookup the plan takes where its ops miss, or alone where `len` is zero
    /// (`FieldPlan::Entry`, `FieldPlan::Hinted`); `None` for every other plan.
    pub(super) entry: Option<quench_runtime::staged::property::EntryKind>,
    /// An own read of the hint's `(layout, slot)` held by value (`FieldPlan::Own`), in place of
    /// `ops`, so the row's plan never lives in a list it addresses; `None` for every other plan.
    pub(super) own: Option<(u32, u16)>,
}

impl RecordPlan {
    /// The polymorphic read of the record's hint `(layout, slot)`: the own-slot read of the hint, else
    /// the site's inline or hashed entries through the VM (`EntryKind::Polymorphic`).
    #[inline(always)]
    pub(crate) fn polymorphic(layout: u32, slot: u16, records: u64) -> Self {
        Self { entry: Some(quench_runtime::staged::property::EntryKind::Polymorphic), ..Self::own(layout, slot, records) }
    }

    /// A read the VM's entry lookup of `kind` answers alone, over the object records the lane bound.
    #[inline(always)]
    pub(crate) fn entry(kind: quench_runtime::staged::property::EntryKind, records: u64) -> Self {
        let none = quench_runtime::staged::ic::IcOp::GuardLayout(0);
        Self { ops: [none, none], len: 0, records, other: None, word: false, store: None, functions: false, nested: None,
            host: None, entry: Some(kind), own: None }
    }

    /// The private name's read of the record (`FieldPlan::Private`), whose atom the lookup names.
    #[inline(always)]
    pub(crate) fn private(atom: u32) -> Self {
        Self::host_read(quench_runtime::staged::property::FieldPlan::Private { atom })
    }
}

impl RecordPlan {
    /// The own-slot read of the hint `(layout, slot)`: one compare of the record's layout id,
    /// whose storage form the site fixed where it fixed one (`own_formed_handler`).
    #[inline(always)]
    pub(crate) fn own_word(layout: u32, slot: u16, records: u64) -> Self {
        let none = quench_runtime::staged::ic::IcOp::GuardLayout(layout);
        Self { ops: [none, none], len: 0, records, other: None, word: false, store: None, functions: false, nested: None, host: None,
            entry: None, own: Some((layout, slot)) }
    }

    /// `own_word` as ops, which a receiver of any object part (`own_other`) or a polymorphic
    /// read (`polymorphic`) extends.
    #[inline(always)]
    pub(crate) fn own(layout: u32, slot: u16, records: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let load = IcOp::LoadSlot { slot, form: quench_runtime::staged::ic::form_of_layout(layout), storage_len: usize::from(slot) + 1,
            rep: quench_runtime::typed_ir::Representation::Tagged };
        Self { ops: [IcOp::GuardLayout(layout), load], len: OWN_PLAN_OPS, records, other: None, word: false, store: None, functions: false, nested: None, host: None, entry: None, own: None }
    }

    /// `own` of a receiver of any object part (`Heap::held_other_receiver`): a function's record
    /// takes the same layout compare.
    #[inline(always)]
    pub(crate) fn own_other(layout: u32, slot: u16, records: u64, heap: *const Vm) -> Self {
        Self { other: Some(heap), functions: true, ..Self::own(layout, slot, records) }
    }

    /// The read of one object's own constant (`IcOp::OwnConstant`) from the receiver's word,
    /// which equals the object's own word (`Vm::own_constant_word_operands`): one compare of the
    /// register, no record addressed.
    #[inline(always)]
    pub(crate) fn own_constant(object: u64, watch: u64, value: u64) -> Self {
        let read = quench_runtime::staged::ic::IcOp::OwnConstant { record: object, watch, value };
        Self { ops: [read, read], len: 1, records: 0, other: None, word: true, store: None, functions: false, nested: None, host: None, entry: None, own: None }
    }

    /// The `length` of the receiver's word read by `length` (`IcOp::ArrayLength` or
    /// `IcOp::StringLength`), no record addressed before it.
    #[inline(always)]
    pub(crate) fn length(length: quench_runtime::staged::ic::IcOp<'static>) -> Self {
        Self { ops: [length, length], len: 1, records: 0, other: None, word: true, store: None, functions: false, nested: None, host: None, entry: None, own: None }
    }

    /// `own_other` of a layout whose storage form `form` the row's site fixed.
    #[inline(always)]
    pub(crate) fn own_other_formed(layout: u32, form: u32, slot: u16, records: u64,
        heap: *const Vm) -> Self {
        let mut plan = Self::own_other(layout, slot, records, heap);
        plan.ops[0] = quench_runtime::staged::ic::IcOp::GuardFormed { id: layout, form };
        plan
    }

    /// The read through a prototype hint whose operands are `guard`, `watch` and `value`
    /// (`IcOp::Held`).
    #[inline(always)]
    pub(crate) fn held(guard: u64, watch: u64, value: u64, records: u64,
        other: Option<*const Vm>) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let held = IcOp::Held { guard, watch, value };
        Self { ops: [held, held], len: 1, records, other, word: false, store: None, functions: false, nested: None, host: None, entry: None, own: None }
    }
}
