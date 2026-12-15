//! The execution-only lane runner: an image body entered at its function's first instruction,
//! and the lane view that entry runs with. Kept outside the lane dispatch's census tree
//! (`quench-lint`'s `lane_dispatch_lines`): it is the interpreter's absence, not its expansion.

#[cfg(not(feature = "lane"))]
use crate::dispatch_fast::lane_roots::{LaneRoot, LaneStart};
#[cfg(not(feature = "lane"))]
use crate::dispatch_fast::LaneFloor;
use crate::engine_prelude::*;
#[cfg(not(feature = "lane"))]
use crate::ext_traits::*;
#[cfg(not(feature = "lane"))]
use quench_runtime::Value;
#[cfg(not(feature = "lane"))]
use quench_runtime::bytecode::Function;
use quench_runtime::vm::ProgramId;
use quench_runtime::vm::program_store::LaneViewInput;
#[cfg(not(feature = "lane"))]
use quench_runtime::vm::dispatch_frame::{ExecutingProgram, PendingGeneralCall};
use quench_runtime::vm::engine_types::LaneView;
#[cfg(not(feature = "lane"))]
use quench_runtime::vm::engine_types::{
    ActivationShape, Ip, LaneContext, LaneOperand, LaneRow, NO_CALL_LINK, RecordDraft, Registers,
    SpecializedRegion,
};

/// `function`'s view of `input.code`, derived with this VM's facts (`Vm::entry_lane_view`,
/// `Vm::view_any_in_lane` and `frame_state_in_lane`).
#[cfg(feature = "lane")]
pub(crate) fn view_in_lane(
    vm: &Vm,
    program: ProgramId,
    function: u32,
    image: bool,
    input: LaneViewInput<'_, '_>,
) -> LaneView {
    let mut view = crate::dispatch_fast::derive_lane_view(
        function,
        input.code,
        input.constants,
        (vm.heap_reads(), vm.specializations()),
        input.kind,
        input.live,
        input.sites,
        crate::compiled::admission::record_plan(vm, input.kind),
        vm.profile.proper_tail_calls,
        input.typed,
        vm.programs.tiers(),
        &|pc| vm.site_placed(program, function, pc),
        &|columns| vm.queue_placements(program, function, columns),
    );
    // Where an image's bodies are the only code, the lane takes on every record they leave at.
    if image && !vm.execution.interprets() {
        view.admit_every_record();
    }
    view
}

/// Execution-only support runs no record: the view's only entry is the function's first
/// instruction, where its image body runs (`run_ahead_frame`); every other record steps in the
/// general loop.
#[cfg(not(feature = "lane"))]
pub(crate) fn view_in_lane(
    vm: &Vm,
    _program: ProgramId,
    function: u32,
    _image: bool,
    input: LaneViewInput<'_, '_>,
) -> LaneView {
    ahead_lane_view(function, input.code, input.constants, vm.programs.tiers())
}

/// The lane view of an execution-only build: its records are entered only at the first, where
/// `run_ahead_frame` runs the image; records keep operands for its helpers and carry no handler.
#[cfg(not(feature = "lane"))]
fn ahead_lane_view(
    function_id: u32,
    function: &Function,
    constants: &[Value],
    tiers: &'static quench_runtime::vm::tier_policy::Tiers,
) -> LaneView {
    let (records, entries, accumulator_registers) = ahead_body_state(function, constants);
    LaneView {
        function: quench_rows::FunctionId::from_raw(function_id),
        start: std::cell::Cell::new(records.base()),
        records,
        entries,
        tiers,
        cap: quench_rows::depth_state::CapFor::of(quench_runtime::jit_mode::process()),
        memory_register: None,
        activation: ActivationShape::of(function),
        this_rows: true,
        target_body: std::cell::OnceCell::new(),
        _string_case_filters: Box::new([]), environment_window: None,
        returns_from_entry: false,
        loops: Box::new([]), loop_at_backedge: Box::new([]),
        vector_regions: Box::new([]),
        prologue: SpecializedRegion::fresh_prologue(),
        tier: std::cell::OnceCell::new(),
        entry: crate::compiled::entry_cell::EntryCell::new(),
        accumulator_registers,
        plain_backward_jump_sites: 0,
        field_records: Box::new([]), name_records: Box::new([]),
        int_speculating: Box::new([]),
        allocations: Box::new([]),
        placements: Default::default(),
        speculative_registers: Box::new([]),
        keyed: Default::default(), keyed_retired: Default::default(),
        keyed_demands: Default::default(), keyed_calls: Default::default(),
    }
}

/// The body's record region, its entry bits and its accumulator slots, all sized by its code.
#[cfg(not(feature = "lane"))]
fn ahead_body_state(function: &Function, constants: &[Value]) -> (SpecializedRegion, Box<[u64]>, Box<[u16]>) {
    let count = function.code.len();
    let records = SpecializedRegion::new(body_records(function, constants), false);
    let accumulators = vec![crate::dispatch_fast::NO_ACCUMULATOR; count].into_boxed_slice();
    (records, first_entry_bits(count), accumulators)
}

/// The entry bits of a body of `count` records: only its first record is an entry.
#[cfg(not(feature = "lane"))]
fn first_entry_bits(count: usize) -> Box<[u64]> {
    let mut entries = vec![0u64; count.div_ceil(u64::BITS as usize)];
    if let Some(first) = entries.first_mut() {
        *first = 1;
    }
    entries.into_boxed_slice()
}

/// The body's records without handlers: the bytecode's result, operands and immediate metadata,
/// which its helpers read (`body_calls::ends_run`, `LanePlainEntry`, the general step).
#[cfg(not(feature = "lane"))]
fn body_records(function: &Function, constants: &[Value]) -> Box<[RecordDraft]> {
    function
        .instructions()
        .enumerate()
        .map(|(pc, instruction)| {
            let operand = crate::dispatch_fast::operand_in_lane(instruction, pc, constants)
                .unwrap_or(LaneOperand { imm: 0 });
            let c = if instruction.op() as u16 == quench_runtime::bytecode::index::ARGUMENT_GET {
                function.registers
            } else {
                instruction.c()
            };
            let record = RecordDraft::new(
                LaneRow::NONE,
                instruction.a(),
                instruction.b(),
                c,
                operand,
                0,
            );
            record.call_link.set(NO_CALL_LINK);
            record
        })
        .collect()
}

/// The frame's run in an execution-only build (`run_fast_lane` without a code generator): the
/// image's body at the frame's first instruction is the lane's only work, and it leaves at the
/// record the general loop continues at. Kept out of line as `run_fast_lane` is.
#[cfg(not(feature = "lane"))]
#[quench_macros::ext(AheadRunnerVm)]
impl Vm {
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    /// # Safety
    /// The caller holds the entry's view live for this entire frame.
    pub(crate) unsafe fn run_ahead_frame(
        &mut self,
        code: &ResidualProgram,
        program: ProgramId,
        view: *const LaneView,
        frame: &mut usize,
        pc: usize,
        pending: &mut Vec<PendingGeneralCall>,
        executing: &mut ExecutingProgram,
        inline_calls: bool,
    ) -> usize {
        if pc != 0 {
            return pc;
        }
        // SAFETY: the cursor's view outlives the run.
        let view = unsafe { &*view };
        let function = self.frames[*frame].function;
        let entered = self.enter_lane_floor(code, program);
        let start = frame_start(
            self, code, program, *frame, view, pending, executing, inline_calls, entered.cell,
        );
        // SAFETY: the view outlives the run, as the caller's contract requires.
        let (pc, next) = unsafe { self.drive_first_body(start, entered, view, function) };
        *frame = next;
        pc
    }

    /// Drives the entry frame's first body from `start`: the record it leaves at, and the frame it ends in.
    ///
    /// # Safety
    /// The view outlives the run.
    unsafe fn drive_first_body(
        &mut self,
        start: LaneStart<'_>,
        entered: LaneFloor,
        view: &LaneView,
        function: u32,
    ) -> (usize, usize) {
        let conditions = start.conditions;
        let mut context = self.context_for_start(start);
        let ip = self.drive_lane(&mut context, entered, conditions, |cx| {
            enter_first_body(cx, view, function)
        });
        // SAFETY: `ip` is a record of the context's own body, and the context's base precedes it.
        let pc = unsafe { ip.offset_from(context.base) as usize };
        (pc, context.frame())
    }
}

/// Bind the entry frame's memory and fall back to its first record if no image exists.
#[cfg(not(feature = "lane"))]
fn enter_first_body(cx: *mut LaneContext, view: &LaneView, function: u32) -> Ip {
    // SAFETY: the driver provides exclusive access to the initialized context for this entry.
    unsafe { (*cx).memory = crate::dispatch_fast::frame_memory_view(cx, view, (*cx).registers) };
    crate::dispatch_fast::body_calls::enter_frame_body(cx, function).unwrap_or(view.records())
}

/// The frame's lane start (`run_ahead_frame`): its registers, receiver, view and floor.
#[cfg(not(feature = "lane"))]
#[allow(clippy::too_many_arguments)]
fn frame_start<'a>(
    vm: &mut Vm,
    code: &'a ResidualProgram,
    program: ProgramId,
    frame: usize,
    view: &LaneView,
    pending: &'a mut Vec<PendingGeneralCall>,
    executing: &'a mut ExecutingProgram,
    inline_calls: bool,
    floor: *const std::sync::atomic::AtomicUsize,
) -> LaneStart<'a> {
    LaneStart {
        code,
        program,
        root: LaneRoot::Frame(frame),
        registers: Registers(vm.frames[frame].registers.as_mut_ptr()),
        base: view.records(),
        this: vm.frame_lane_this(frame),
        pending,
        executing,
        inline_calls,
        conditions: Admission::script_host_condition(
            inline_calls
                && code.kind != quench_runtime::bytecode::ProgramKind::Wasm
                && frame + 1 == vm.frames.len(),
        ),
        script_constructs: code
            .function_get(vm.frames[frame].function as usize)
            .is_some_and(|function| {
                function.dispatch == quench_runtime::bytecode::DispatchClass::General
            }),
        floor,
    }
}
