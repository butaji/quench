//! The interpreter's register frame: `staged` rows over the live file, a move or constant, a
//! jump, an allocation, a suspension (`suspends`).

use super::completions::return_record_in_lane;
use quench_runtime::staged::Arenas;
use super::lane_reads::Reads;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::RegisterWindow;
use quench_runtime::bytecode::{Atom, Operand, Register};
use quench_runtime::staged::{
    Allocation, ArithFrame, Concrete, Constant, Edge, EnvironmentFrame,
    Float64, Form, Frame, GeneralBinary, GlobalBinding, Int32, LocalStep,
    NumberOperation, NumericFrame, Operation, Protocol, Step, WasmFrame, WasmRep,
};
use quench_facts::fact_edge::{EdgeEvent, FactEdge};
use quench_runtime::typed_ir::Type;

/// Binds the stage to the lane's heap, whose arenas (the array, object and extras records among them)
/// the stage's ids resolve against. Bound only when the frame requests records, so a proven span needs
/// no lookup.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn bind_arenas(stage: &mut Concrete<Arenas>, machine: &Vm) {
    *stage = Concrete::storing_in(machine);
}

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
pub(crate) use env_frames::{
    aliases_arguments, owned_slot_write, uncaptured_store, window_slot_write,
};
#[path = "lane_frame/fields.rs"]
mod fields;
#[macro_use]
#[path = "lane_frame/numeric_frame.rs"]
mod numeric_frame;
#[path = "lane_frame/property_frame.rs"]
mod property_frame;
pub(crate) use fields::*;
#[path = "lane_frame/row_select.rs"]
mod row_select;
use row_select::{select_decode, select_step_row};
#[path = "lane_frame/row_frames.rs"]
mod row_frames;
use row_frames::*;
#[macro_use]
#[path = "lane_frame/literal_frame.rs"]
mod literal_frame;
pub(crate) use literal_frame::{literal_row, literal_step};
#[path = "lane_frame/operator_frame.rs"]
mod operator_frame;
pub(crate) use operator_frame::operator_frame_row;
use operator_frame::element_row;
pub(crate) use operator_frame::{OperatorFrame, operator_frame};
#[path = "lane_frame/row_families.rs"]
mod row_families;
use row_families::*;
#[path = "lane_frame/row_handlers.rs"]
mod row_handlers;
pub(crate) use row_handlers::*;
#[path = "lane_frame/jumps.rs"]
mod jumps;
pub(crate) use jumps::*;
#[path = "lane_frame/jump_compare.rs"]
mod jump_compare;
pub(crate) use jump_compare::select_compare_step;
#[path = "lane_frame/property_misses.rs"]
mod property_misses;
pub(crate) use property_misses::property_miss_dispatch;
#[path = "lane_frame/compare_flags.rs"]
pub(crate) mod compare_flags;
use compare_flags::*;
#[path = "lane_frame/compare_jumps.rs"]
pub(crate) mod compare_jumps;
pub(crate) use compare_jumps::*;
/// Run a dense store at its own record, including its observation and miss.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn span_store<const OP: u16>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    known: Option<crate::dispatch_fast::operand_feedback::OperandKinds>,
    ordinary: bool,
    typed: impl FnOnce() -> bool,
) -> Result<(), Handler> {
    use crate::dispatch_fast::operand_feedback::{OperandKinds, note_element, note_element_kinds};
    let mut stage = read_stage(cx);
    let mut frame = row_frame::<OP, ACC_NONE, FLAG_SET>(cx, r, ip, i, view);
    // `ordinary`: the store rests on the ordinary-elements proof (`rests_on_ordinary`), so it adds in place.
    frame.ordinary = ordinary.then(|| ordinary_shape(i));
    // The span belongs to the frame. Strictness belongs to the instruction.
    let Some(operation) = LaneFields::<OP>(i).decode() else {
        return Err(general_step_in_lane);
    };
    let Step::Value(word) = step_row::<OP, _>(&mut stage, &mut frame, operation) else {
        return Err(crate::dispatch_fast::element_protocol_row(false, typed()).dispatch());
    };
    if unsafe { crate::dispatch_fast::operand_feedback::collects_feedback(cx) } {
        // SAFETY: this is the store's record, including in a fused sequence.
        unsafe {
            match known {
                Some(kinds) => note_element_kinds(cx, ip, kinds),
                None => note_element(cx, ip, OperandKinds::DENSE, Value::from_bits(word)),
            }
        }
    }
    Ok(())
}

/// Whether the store record `i` runs its ordinary-elements row (`quicken_ordinary_store`, either key rule): the
/// record's own row is the fact, retired by its stamps, so a fused link that runs the record stores through it too.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn rests_on_ordinary(i: &LaneInstruction) -> bool {
    const ORDINARY: [LaneRow; 2] = [
        lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, FLAG_ORDINARY, false),
        lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, FLAG_ORDINARY, true),
    ];
    ORDINARY.iter().any(|row| row.handler() == i.handler())
}

/// The receiver shape the element write record `i`, on its ordinary row, keeps as its site fact
/// (`Vm::lookup_clear_shape`, written by `note_clear_shape`): the record's `mode` word, which no fusion
/// writes while the record is on that row. Zero, the empty shape, until a store proves one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn ordinary_shape(i: &LaneInstruction) -> u32 {
    i.mode as u32
}

/// The site fact of the ordinary element write record `i`: its receiver shape (`ordinary_shape`) where the
/// record rests on the ordinary-elements proof (`rests_on_ordinary`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn ordinary_site(i: &LaneInstruction) -> Option<u32> {
    rests_on_ordinary(i).then(|| ordinary_shape(i))
}

#[path = "generated_row_slow.rs"]
mod generated_row_slow;
pub(crate) use generated_row_slow::{field_read_slow_row, typed_key_store_misses, typed_nil_store};
#[path = "lane_frame/generated_selectors.rs"]
mod generated_selectors;
pub(crate) use generated_selectors::*;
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
#[path = "lane_frame/unary_rows.rs"]
mod unary_rows;
pub(crate) use unary_rows::*;
#[path = "lane_frame/lane_values.rs"]
mod lane_values;
pub(crate) use lane_values::*;
#[path = "lane_frame/names_step.rs"]
mod names_step;
use names_step::*;
#[path = "lane_frame/string_types.rs"]
mod string_types;
use string_types::*;

/// The hand-off of a call the lane frame admitted (`LaneCall::activate`): over the lane context,
/// the caller's registers, the call record and where it is, the admitted entry, the plain depth the
/// room was admitted at, and the bound `this`, the callee's window filled and its plain header pushed
/// or its leaf entered: the callee's registers and first record, the context already switched to them.
pub(crate) type CallActivation = unsafe fn(
    *mut LaneContext,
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
    /// The lane context, which `activate` takes.
    context: *mut LaneContext,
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

/// The slots a local row addresses (`LaneFrame::local_slot`): the address of local 0 and how many locals
/// it bounds. A window's or a Wasm activation's locals are `UNBOUNDED`, as the window holds every slot a
/// row names; a frame's are its live locals.
#[derive(Clone, Copy)]
pub(crate) struct LocalSlots {
    first: *mut Value,
    len: usize,
}

impl LocalSlots {
    /// The bound of slots a window holds: every slot a local row names is inside it.
    pub(crate) const UNBOUNDED: usize = usize::MAX;
}

/// The plain lane frame: a row of the live activation.
pub(crate) const MODE_PLAIN: u8 = 0;

/// The interpreter's frame: the live register file and the accumulator view a producer
/// carries. `ACC` names the record's accumulator field (`read`); `MODE` is the row kind the frame steps
/// (`MODE_PLAIN`, `MODE_OPERATOR`, `MODE_LITERAL`), whose differing answers are const-folded.
pub(crate) struct LaneFrame<const ACC: u8, const MODE: u8 = MODE_PLAIN> {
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
    /// The activation's local slots, for a staged local operation (`local_slot`); `None` where the row has none.
    locals: Option<LocalSlots>,
    /// The lane context and what it makes, for a staged allocation or deletion row.
    host: Option<LaneHost>,
    /// The capture stores of the running lane, for a staged capture store.
    captures: Option<CaptureStores>,
    /// The running lane's steady decisions, for a staged comparison jump.
    decisions: Option<Decisions>,
    /// The slots the running function's captures read from (`capture_reads`), for a staged capture read.
    capture_slots: Option<*const usize>,
    /// The heap whose records a row reads in place (`Frame::for_in_valid_flags`), where the row is one
    /// that does (`Decoder::Names`).
    heap: Option<*const Vm>,
    /// The running frame's `this` where the lane's context word does not hold it (`this_in_lane`),
    /// read only by a row that asks for `this`.
    frame_this: Option<*mut LaneContext>,
    /// The running function's `arguments` count in a local slot (`FLAG_WINDOW`, `FLAG_SET`, or plain
    /// slot read via `read_arguments_count`), read only by the row that asks for it.
    arguments: Option<(*mut LaneContext, u8)>,
    /// The running activation's kept `arguments` binding (`kept_arguments_binding` and whether to
    /// materialize `FLAG_KEPT_OBJECT` vs marker), read only by a local read of that slot.
    kept_binding: Option<(*mut LaneContext, bool)>,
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
    /// The lane context whose pure operators (`generic_binary_values`, `generic_unary_values`) answer the general
    /// binary or unary operator a row leaves where its words do not decide it (`ArithFrame::general_binary`, a
    /// template part's ToString of a Number), where the row takes them (`ArithFrame::general_operators`).
    operators: Option<*mut LaneContext>,
    /// The lane context for the fast answers of a protocol step (`fast_protocol_step`), for
    /// the row that makes one (`Decoder::Names`).
    names: Option<*mut LaneContext>,
    /// The lane context a Wasm GC value row's call-out runs in (`wasm_gc_in_lane`), and the record an
    /// indirect target's reference call is at (two records on: the receiver's constant, then the call),
    /// where the row is one.
    gc_values: Option<(*mut LaneContext, super::Ip, GcValueStep)>,
    /// The environment clone a `CloneEnv` row makes (`clone_environment_of`).
    clones: Option<EnvironmentClones>,
    /// The iterator cleanup stack an `IteratorCleanupPush`/`Pop` row keeps (`iterator_push_in_lane`).
    cleanups: Option<IteratorCleanups>,
    /// The string-case index a `StringCaseIndex` row answers (`case_index_in_lane`).
    string_cases: Option<StringCases>,
    /// The running function, which a `LoadCallee` row reads (`running_callee`), where the row is one.
    callee: Option<*mut LaneContext>,
    /// The lane context and the VM's Wasm global load and store, for a staged instance-state row
    /// (`Decoder::WasmState`).
    globals: Option<WasmGlobals>,
    /// The function's linear memory a direct access row addresses (`Decoder::WasmMemory`): the base
    /// and length the view resolved (`MemoryView::extent`).
    memory: Option<std::ptr::NonNull<[u8]>>,
    /// The lane context's resolver of a Wasm memory value, for a generic memory row that names its
    /// memory by register (`WasmFrame::wasm_memory`), where the row is one (`Decoder::WasmMemory`).
    memories: Option<WasmMemories>,
    /// The lane context for the proof span of a proved element row (`FLAG_SET`, `proof_span`).
    element_span: Option<*mut LaneContext>,
    /// The receiver shape the record's site proved hook-free (`ordinary_site`), where the row rests on the
    /// ordinary-elements proof of its array (`FLAG_ORDINARY`), so it adds elements; `None` elsewhere.
    ordinary: Option<u32>,
    /// The lane context's vector heap callbacks, for a SIMD row (`Decoder::WasmVector`).
    vectors: Option<WasmVectors>,
    /// The constants, local slots and outer captures the staged row's operands name.
    reads: Reads,
    /// The lane context and the record whose feedback byte an arithmetic row notes where it leaves int32
    /// (`ArithFrame::observe_operands`), where the record has one (`notes_number_operands`).
    pub(crate) feedback: Option<(*mut LaneContext, super::Ip)>,
    /// The plan of the named read the frame runs, as its record holds it (`RecordPlan`).
    plan: Option<RecordPlan>,
    /// The call record a call row runs (`LaneCall`), for the frame's call hooks.
    call: Option<LaneCall>,
    /// The object a `GetField` of a local slot reads, where the local holds a plain value
    /// (`plain_local_operand`); `PropertyFrame::local_base` answers it. `None` otherwise.
    local_object: Option<u64>,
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
    /// The lane context whose completion a raw `WasmReturn64` row hands its returned word
    /// (`lane_complete_wasm_activation`), where the row is one (`returns_raw_row`). `None` otherwise.
    wasm_return: Option<*mut LaneContext>,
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
pub(crate) use fused::fused_row;
pub(crate) use fused::chain_closes_at;
#[cfg(feature = "lane")]
pub(crate) use fused::{fuse_chains, fuse_rows};
