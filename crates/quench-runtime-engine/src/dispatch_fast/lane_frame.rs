//! The interpreter's register frame: `staged` rows over the live file, a move or constant, a
//! jump, an allocation, a suspension (`suspends`).

use super::completions::return_record_in_lane;
use super::lane_reads::Reads;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::RegisterWindow;
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::{
    Allocation, CallOut, Comparison, Concrete, Constant, Edge, EnvironmentFrame, Float64, Form,
    Frame, GlobalBinding, Int32, IntFact, NumberOperation, NumericFrame, LocalStep, Operation, Protocol, Step,
    WasmFrame, WasmRep,
};
use quench_runtime::typed_ir::Type;

/// The maker of a frame's heap values: allocates in the lane context it is given and runs no
/// guest code; `None` leaves the instruction to the general path.
type AllocationMaker = unsafe fn(*mut (), Registers, Allocation) -> Option<Value>;

/// The definer of a frame's array literal element (`define_element_in_lane`): the VM's definition of
/// `value` at `index` into the literal array `array`; false leaves the definition to the general path.
type ElementDefiner = unsafe fn(*mut (), u64, u32, u64) -> bool;

/// The deleter of a frame's own `delete base[key]` hit: the `true` of a deletion that runs no
/// guest code; `None` leaves the instruction to the general path.
type PropertyDeleter = unsafe fn(*mut (), Value, Value) -> Option<Value>;

/// The reader of a frame's by-name load: the value of `atom` under a binding the record's first
/// run resolved, which runs no guest code; `None` leaves the instruction to the residual.
type NameReader = unsafe fn(*mut (), NameRead, u32) -> Option<Value>;

/// The fast answer of a `Names` row's protocol step over its operands (`fast_protocol_step`), which runs no
/// guest code; `None` leaves the step to the row's miss.
type NamesStep = unsafe fn(*mut (), Protocol, [Option<Value>; 2]) -> Option<Value>;

/// The values a keeping activation kept (`kept_values`).
type KeptValues = unsafe fn(*mut ()) -> Option<(u16, *const Value)>;

/// The test of a receiver's constant fields through a cache site (`constant_fields_value`), which
/// reads one entry and a shape.
type ConstantFieldsTest = unsafe fn(*mut (), Value, u16) -> bool;

/// How a by-name load's record reads its name once resolved (`name_resolution`).
#[derive(Clone, Copy)]
pub(crate) enum NameRead {
    /// The active realm's function for the native the name stands for (`Vm::intrinsic_natives`).
    Native,
    /// An intrinsic name's value (`Vm::intrinsic_name_value`).
    Intrinsic,
    /// The global object's own data field the record's hint names.
    Field(quench_runtime::vm::FieldCache),
    /// The active realm's global lexical binding the record's hint locates by index (`slot`), taken
    /// only while it is the name's and initialized (`Vm::global_lexical_at`). Subsumes the hand
    /// `lane_load_name_lexical`.
    Lexical(quench_runtime::vm::FieldCache),
}

/// What a by-name load's record resolved its name to: the global `undefined`, a constant no
/// binding changes, or a read of the VM's heap.
#[derive(Clone, Copy)]
pub(crate) enum NameBinding {
    Undefined,
    Read(NameRead),
}

#[macro_use]
#[path = "lane_frame/staged_macros.rs"]
mod staged_macros;
#[path = "lane_frame/hosts.rs"]
mod hosts;
use hosts::*;
#[path = "lane_frame/host_reads.rs"]
mod host_reads;
use host_reads::*;
#[path = "lane_frame/record_plan.rs"]
mod record_plan;
pub(crate) use record_plan::*;
#[path = "lane_frame/lane_plans.rs"]
mod lane_plans;
pub(crate) use lane_plans::*;
#[path = "lane_frame/frame_state.rs"]
mod frame_state;
pub(crate) use frame_state::*;
#[path = "lane_frame/env_frames.rs"]
mod env_frames;
#[path = "lane_frame/frame_trait.rs"]
mod frame_trait;
use env_frames::*;
pub(crate) use env_frames::aliases_arguments;
#[path = "lane_frame/fields.rs"]
mod fields;
#[path = "lane_frame/numeric_frame.rs"]
mod numeric_frame;
#[path = "lane_frame/property_frame.rs"]
mod property_frame;
pub(crate) use fields::*;
#[path = "lane_frame/row_frames.rs"]
mod row_frames;
use row_frames::*;
#[path = "lane_frame/row_families.rs"]
mod row_families;
use row_families::*;
#[path = "lane_frame/row_handlers.rs"]
mod row_handlers;
pub(crate) use row_handlers::*;
#[path = "lane_frame/jumps.rs"]
mod jumps;
pub(crate) use jumps::*;
#[path = "lane_frame/property_misses.rs"]
mod property_misses;
pub(crate) use property_misses::{property_miss_of, reads_this};
#[path = "lane_frame/target_runs.rs"]
mod target_runs;
pub(crate) use target_runs::*;
#[path = "lane_frame/compare_flags.rs"]
mod compare_flags;
use compare_flags::*;
#[path = "lane_frame/compare_jumps.rs"]
mod compare_jumps;
pub(crate) use compare_jumps::*;
#[path = "lane_frame/generated_shards.rs"]
mod generated_shards;
pub(crate) use generated_shards::*;
#[path = "lane_frame/protocol_rows.rs"]
mod protocol_rows;
pub(crate) use protocol_rows::*;
#[path = "lane_frame/call_forms.rs"]
mod call_forms;
pub(crate) use call_forms::*;
#[path = "lane_frame/operator_rows.rs"]
mod operator_rows;
pub(crate) use operator_rows::*;
#[path = "lane_frame/lane_values.rs"]
mod lane_values;
pub(crate) use lane_values::*;
#[path = "lane_frame/names_step.rs"]
mod names_step;
use names_step::*;
#[path = "lane_frame/string_types.rs"]
mod string_types;
use string_types::*;

/// The hand-off of a call the lane frame admitted (`LaneCall::activate`): over the lane context
/// (erased), the caller's registers, the call record and where it is, the admitted entry, the plain
/// depth the room was admitted at, and the bound `this`, the callee's window filled and its plain
/// header pushed or its leaf entered: the callee's registers and first record, the context already
/// switched to them.
pub(crate) type CallActivation = unsafe fn(
    *mut (),
    Registers,
    Ip,
    *const LaneInstruction,
    *const ScriptCallTarget,
    usize,
    Value,
) -> Resumed;

/// The static form of a call row (`protocol_row` of `MISS`, `call_form`): its leaf form (`NOT_LEAF`
/// for a plain activation), its argument count (`ANY_ARGC` where the record's immediate holds it),
/// whether its receiver is its function's `undefined` register (`script_call_prove_miss`'s `PLAIN`), and
/// whether it returns its callee's completion (`protocol_misses::script_call::RETURNS`).
#[derive(Clone, Copy)]
pub(crate) struct CallForm {
    leaf: LeafForm,
    argc: u16,
    plain: bool,
    returns: bool,
    /// The callee runs in a VM frame its activation pushes (`frame_call_activation`), with no lane entry.
    frame: bool,
}

/// The call record a call row runs (`protocol_row`), erased of its host so the frame names no `H`:
/// what `CallFrame`'s hooks read of the lane (`lane_frame::staged_ops`), and what `call_entry` and
/// `call_room` admitted, for the hooks past them.
pub(crate) struct LaneCall {
    /// The lane context (`*mut LaneContext`), which `activate` takes.
    context: *mut (),
    /// The running lane's stack (`Vm::lane_stack`) and the realm's global object, which a sloppy
    /// callee binds for `undefined` and `null`.
    stack: *const LaneStack,
    globals: *const Value,
    /// The call record and where it is.
    record: *const LaneInstruction,
    ip: Ip,
    form: CallForm,
    /// The entry `call_entry` admitted.
    target: std::cell::Cell<*const ScriptCallTarget>,
    /// The plain depth `call_room` admitted the call at (`LaneStack::plain_room`), which the plain
    /// header's push writes past.
    depth: usize,
    activate: CallActivation,
    /// The base a getter's call binds (`Receiver::Base`, `getters::invoke_getter`); `undefined` for a call record.
    base: Value,
}

/// The interpreter's frame: the live register file and the accumulator view a producer
/// carries. `ACC` names the record's accumulator field (`read`).
pub(crate) struct LaneFrame<const ACC: u8> {
    registers: Registers,
    view: Carried,
    /// The register the carried accumulator stands for (the record's field B where `ACC` is
    /// `ACC_B`, `row_frame`); `NO_ACCUMULATOR` elsewhere. A row reads the accumulator only for
    /// this register: another operand it reads (an array literal's element beside its array)
    /// is the file's, which every producer writes.
    accumulated: u16,
    /// The activation's `this` (`LaneContext::this`): `Value::DELETED` where the lane does
    /// not hold it.
    this: Value,
    /// Whether the row trusts the activation's `this` as a direct object (`trusted_this_rows`,
    /// `dispatch_fast::note_lane_this`): the lane checked it once where it bound it, so a read through
    /// `this` takes its record with no tag test.
    trust_this: bool,
    /// The activation's local slots and their count, for a staged local operation.
    locals: Option<(*mut Value, usize)>,
    /// The lane context and what it makes, for a staged allocation or deletion row.
    host: Option<LaneHost>,
    /// The capture stores of the running lane, for a staged capture store.
    captures: Option<CaptureStores>,
    /// The running lane's steady decisions, for a staged comparison jump.
    decisions: Option<Decisions>,
    /// The slots the running function's captures read from (`capture_reads`), for a staged capture read.
    capture_slots: Option<*const usize>,
    /// The heap whose records a row reads in place (`Frame::heap_records`), where the row is one
    /// that does (`Decoder::Names`).
    heap: Option<*const Vm>,
    /// The running frame's `this` where the lane's context word does not hold it (`this_in_lane`),
    /// read only by a row that asks for `this`.
    frame_this: Option<(*mut (), unsafe fn(*mut ()) -> Option<Value>)>,
    /// The running function's `arguments` count in a local slot (`arguments_count`), read only
    /// by the row that asks for it.
    arguments: Option<(*mut (), unsafe fn(*mut (), u16) -> Option<Value>)>,
    /// The running activation's kept `arguments` binding, read only by a local read of that slot
    /// (`FLAG_KEPT_MARKER`, `FLAG_KEPT_OBJECT`): the lane context and `kept_arguments_binding`, which
    /// answers the binding's marker or its object (`EnvironmentFrame::arguments_binding`).
    kept_binding: Option<(*mut (), unsafe fn(*mut (), Registers, u16) -> Option<Value>)>,
    /// The register a keeping activation's kept values follow its registers from (`ArgumentGet`'s
    /// record `c`, the running function's register count), read by `EnvironmentFrame::argument`.
    kept: u16,
    /// The window scope of a row whose names resolve through its scope (`ScopeReads`), where the row is one.
    scope: Option<ScopeReads>,
    /// The running frame's captured environment, for a staged environment row (`Decoder::Names`).
    environment: Option<EnvironmentReads>,
    /// The global object's own data field a global-name store writes through the record's hint,
    /// where the row is a `StoreName` (`global_name_store`).
    global_store: Option<GlobalStore>,
    /// The lane's pure binary operation (`binary_values`), which answers a `Binary` or an
    /// `Equality` call-out a row makes where its words do not decide it (`vm_step`).
    binary: Option<(
        *mut (),
        unsafe fn(*mut (), u32, Value, Value) -> Option<Value>,
    )>,
    /// The lane's pure unary operation (`unary_values`), which answers a `Unary` call-out a generic
    /// row makes where its words do not decide it (a template part's ToString of a Number).
    unary: Option<unsafe fn(*mut (), u32, Value) -> Option<Value>>,
    /// The lane context and the fast answers of a protocol step (`fast_protocol_step`), for
    /// the row that makes one (`Decoder::Names`).
    names: Option<(*mut (), NamesStep)>,
    /// The lane context a Wasm GC value row's call-out runs in (`wasm_gc_in_lane`), and the record an
    /// indirect target's reference call is at (two records on: the receiver's constant, then the call),
    /// where the row is one.
    gc_values: Option<(*mut (), super::Ip, GcValueStep)>,
    /// The environment clone a `CloneEnv` row makes (`clone_environment_of`).
    clones: Option<EnvironmentClones>,
    /// The iterator cleanup stack an `IteratorCleanupPush`/`Pop` row keeps (`iterator_push_in_lane`).
    cleanups: Option<IteratorCleanups>,
    /// The string-case index a `StringCaseIndex` row answers (`case_index_in_lane`).
    string_cases: Option<StringCases>,
    /// The running function, which a `LoadCallee` row reads (`running_callee`), where the row is one.
    callee: Option<(*mut (), unsafe fn(*mut ()) -> Option<Value>)>,
    /// The lane context and the VM's Wasm global load and store, for a staged instance-state row
    /// (`Decoder::WasmState`).
    globals: Option<WasmGlobals>,
    /// The function's linear memory a direct access row addresses (`Decoder::WasmMemory`): the base
    /// and length the view resolved (`MemoryView::extent`).
    memory: Option<(*mut u8, usize)>,
    /// The lane context's resolver of a Wasm memory value, for a generic memory row that names its
    /// memory by register (`WasmFrame::wasm_memory`), where the row is one (`Decoder::WasmMemory`).
    memories: Option<WasmMemories>,
    /// The proof span of the array a proved element row (`FLAG_SET`) reads or stores through, with the
    /// lane context it proves in (`proof_span`).
    element_span: Option<(*mut u8, ElementSpan)>,
    /// The lane context's vector heap callbacks, for a SIMD row (`Decoder::WasmVector`).
    vectors: Option<WasmVectors>,
    /// The constants, local slots and outer captures the staged row's operands name.
    reads: Reads,
    /// The lane context and the record whose feedback byte an arithmetic row notes where it leaves int32
    /// (`NumericFrame::note_beyond_int32`), where the record has one (`notes_number_operands`).
    pub(crate) feedback: Option<(*mut LaneContext, super::Ip)>,
    /// The window of an environment activation's run, where a window record reads its locals
    /// (`FLAG_WINDOW`): the register at its base, whose locals follow its environment and slots
    /// words (`WINDOW_LOCALS`). `None` in a frame's run.
    window: Option<*mut Value>,
    /// The plan of the named read the frame runs, as its record holds it (`RecordPlan`).
    plan: Option<RecordPlan>,
    /// The call record a call row runs (`LaneCall`), for the frame's call hooks.
    call: Option<LaneCall>,
    /// The object a `GetField` of a local slot reads, where the local holds a plain value
    /// (`plain_local_operand`); `PropertyFrame::local_base` answers it. `None` otherwise.
    local_object: Option<u64>,
    /// The VM's element steps an element row's host path runs at its site, where the row is one
    /// that accesses an element (`ElementFrame::index_set_host`, `PropertyFrame::index_get_host`).
    elements: Option<ElementSteps>,
    /// The VM's geometry and length reads a host read row runs (`GeometrySteps`), where the row is
    /// one that reads a view's geometry or a length (`TYPED_LENGTH_SITE`, `GEOMETRY_SITE`).
    geometry: Option<GeometrySteps>,
    /// The VM's stores and adds a named store row joins to, for a store record (`FieldStores`).
    stores: Option<FieldStores>,
    /// The form hint the VM's own-field store left for the store record, which the row writes to
    /// the record once the store completes (`PropertyFrame::field_store_host`).
    stored: Option<quench_runtime::vm::FieldCache>,
    /// The element kind a typed element row (`TYPED_KIND_SITES`) observed, and the typed array record
    /// pages the view proof reads (`Heap::typed_view_directory`); none elsewhere.
    typed: Option<(
        quench_runtime::staged::typed_elements::NativeKind,
        (*const usize, usize),
    )>,
    /// The VM's Math calls, for a Math row (`PropertyFrame::math_call`); none elsewhere.
    math: Option<MathCalls>,
    /// The VM's entry lookups the running lane makes at the row's site, for a row whose plan takes
    /// one (`PropertyFrame::field_entry`); none elsewhere.
    entries: Option<EntryReads>,
    /// The lane context and the completion a raw `WasmReturn64` row hands its returned word
    /// (`lane_complete_wasm_activation`), where the row is one (`returns_raw_row`). `None` otherwise.
    wasm_return: Option<(*mut (), unsafe fn(*mut (), Value) -> Option<Resumed>)>,
    /// The lane context and the leaf form of a `Return` record (`return_form`), where the row is one:
    /// its completion in the lane is `Frame::ret`. `None` otherwise.
    returns: Option<(*mut LaneContext, u8)>,
    /// The row's double result keeps its double bits, not an int32 canonical form: set for a fused
    /// record's raw producer (its `mode` raw mask: `raw_bit(0)` for `A`, or a last link with `MODE_RAW_OUT`),
    /// whose one reader is the next Number row. A NaN still canonicalizes (`write`).
    raw_result: bool,
    /// Every register operand the record reads is an int32 its view proved (`slot_kinds`): read
    /// untested.
    operands_int: bool,
    /// Every operand the record reads is a register (`register_operands`, proved by the row): an
    /// operand's payload is its register, read without its kind.
    register_operands: bool,
    /// How the running activation suspends in place, for a staged suspension row.
    suspends: Option<LaneSuspends>,
    /// The activation entries of the running lane context, for a staged prologue row (`PrologueFrame`);
    /// none elsewhere.
    entry: Option<EntryHost>,
    /// The loop site a backward jump's `BackEdge` row polls and counts at (`at_loop_edge`); none elsewhere.
    edge: Option<LoopEdge>,
}

#[path = "lane_frame/staged_ops.rs"]
pub(crate) mod staged_ops;
pub(crate) use staged_ops::*;
#[path = "lane_frame/loop_edge.rs"]
pub(crate) mod loop_edge;
pub(crate) use loop_edge::{EdgeAt, LoopEdge};
#[path = "lane_frame/suspends.rs"]
pub(crate) mod suspends;
pub(crate) use suspends::*;

// The fusion handlers and their install passes (`fuse_rows`, `fuse_chains`), in their own module.
#[path = "lane_frame/fused.rs"]
pub(crate) mod fused;
pub(crate) use fused::{chain_row, fused_row, is_window_row};
#[cfg(feature = "jit")]
pub(crate) use fused::{fuse_chains, fuse_rows};

// `generated_row`'s body, once per shard (`generated_row_shard`).
/// Whether a generated row's frame trusts the activation's `this`: an untrusted shard reads this,
/// `trusted_this_rows` declares its own.
const TRUSTS_THIS: bool = false;
