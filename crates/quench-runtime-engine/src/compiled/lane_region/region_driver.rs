use super::*;

#[path = "region_driver/helpers.rs"]
mod helpers;
use helpers::*;

/// The flat table holding each `(key, value)` at its key, sized to the largest key.
pub(crate) fn flat_table<T>(entries: impl IntoIterator<Item = (usize, T)>) -> Vec<Option<T>> {
    let entries: Vec<(usize, T)> = entries.into_iter().collect();
    let mut table: Vec<Option<T>> = Vec::new();
    table.resize_with(
        entries.iter().map(|(key, _)| key + 1).max().unwrap_or(0),
        || None,
    );
    for (key, value) in entries {
        table[key] = Some(value);
    }
    table
}

pub(crate) struct RegionSpecializer<'p> {
    pub(crate) function_id: u32,
    pub(crate) unit: &'p super::super::lane_unit::Unit,
    pub(crate) helpers: LaneHelpers,
    pub(crate) fields: &'p FieldSites,
    pub(crate) global_reads: &'p quench_runtime::vm::global_facts::GlobalReads,
    pub(crate) facts: VmFacts<'p>,
    pub(crate) generic: &'p [usize],
    pub(crate) direct: &'p DirectSites,
    pub(crate) frame_captures: &'p [(usize, usize)],
    pub(crate) isa: &'p dyn cranelift_codegen::isa::TargetIsa,
    /// An OSR region's field reads answered from the entry record, by unit PC and entry
    /// word (`osr_loop::field_word`).
    pub(crate) entry_fields: &'p EntryWords,
    /// The unit PCs of element reads observed to hold Numbers (sorted): each leaves where its
    /// element is not one, and its result is typed a Number.
    pub(crate) number_reads: &'p [super::super::facts::ObservedRead],
    /// The registers whose values at entry were int32s: candidates for an int32 entry contract
    /// (`refine_inductive_inputs`), kept where every definition in the loop yields an int32.
    pub(crate) int_entries: &'p [(Register, IntRange)],
    /// The registers whose values at entry were doubles: with `int_entries`, candidates for a
    /// Number entry contract (`refine_inductive_inputs`) where an int32 one fails.
    pub(crate) number_entries: &'p [Register],
    /// The registers whose values at entry were strings: a loop array they hold is no view, its
    /// reads take the string row (`Lowering::string_or_row`), which reads any value.
    pub(crate) string_entries: &'p [Register],
    /// The capture slots that held typed arrays at compilation (`Observation::typed_captures`).
    pub(crate) typed_captures: &'p [u16],
    /// The capture slots that held int32s at compilation (`Observation::int_captures`).
    pub(crate) int_captures: &'p [u16],
    /// The kind each loop array's register held at entry (`Observation::typed_kinds`): an array's
    /// reads and writes keep their own kind's arm, not a walk over every kind.
    pub(crate) typed_kinds: &'p [(Register, quench_runtime::tier_surface::TypedArrayKind)],
    pub(crate) plan: RegionPlan,
    /// The gate's proof that this region's compile may run (minted by `specialize`).
    pub(crate) admitted: super::super::admission::CompiledUnit,
}

/// Notes that the lowering wrote a value of the wrong representation (`register_define`).
pub(super) fn note_mismatch() {
    MISMATCH.with(|mismatch| mismatch.set(true));
}

/// Whether the current lowering wrote a representation mismatch.
pub(super) fn mismatched() -> bool {
    MISMATCH.with(std::cell::Cell::get)
}

/// Notes why the lowering declines, for `QUENCH_TRACE=aot-lanes`; the first reason stands.
pub(super) fn declined(why: &'static str, pc: usize) {
    DECLINED.with(|declined| {
        if declined.get().is_none() {
            declined.set(Some((why, pc)));
        }
    });
}

/// What `lower_body` lowers a lane body from: the function's unit, its helpers, the proved fields and the VM's facts.
pub(crate) struct BodyRequest<'a> {
    pub(crate) program: &'a ResidualProgram,
    pub(crate) function_id: u32,
    pub(crate) unit: &'a super::super::lane_unit::Unit,
    pub(crate) helpers: LaneHelpers,
    pub(crate) fields: &'a FieldSites,
    pub(crate) global_reads: &'a quench_runtime::vm::global_facts::GlobalReads,
    pub(crate) vm: VmFacts<'a>,
    pub(crate) generic: &'a [usize],
    pub(crate) direct: &'a DirectSites,
    pub(crate) frame_captures: &'a [(usize, usize)],
    pub(crate) entry: Option<usize>,
    pub(crate) number_reads: &'a [super::super::facts::ObservedRead],
    pub(crate) views: ElementViews,
    pub(crate) admitted: super::super::admission::CompiledUnit,
}

/// Lowers `request`'s unit (`lane_unit::unit`) as a lane body, whose field cache sites `fields`
/// gives the proved shapes and slots of; `None` where it does not lower.
pub(crate) fn lower_body(request: BodyRequest<'_>) -> Option<LoweredLane> {
    let isa = super::super::jit_backend::target_isa()?;
    reset_lowering_notes();
    let program = request.program;
    let function_id = request.function_id;
    let unit = request.unit;
    let helpers = request.helpers;
    let vm = request.vm;
    let entry = request.entry;
    let body = body_specializer(request, &*isa);
    let (abi, scalar) = scalar_entry(program, &body, entry);
    let region = RegionSpecializer {
        facts: VmFacts {
            scalar: abi.filter(|_| scalar.is_some()),
            ..vm
        },
        ..body
    }
    .specialize(program)
    .inspect_err(|_| report_declined_lowering(helpers, function_id, unit))
    .ok()?;
    let proven = proven_lowering(program, &body, &region);
    super::super::residuals::report_clif(function_id, &region.function);
    let clif = native_dump_directory().map(|_| region.function.to_string());
    Some(LoweredLane {
        region,
        clif,
        scalar,
        proven,
    })
}

/// The region specializer for `request`'s unit, before its scalar entry or its region is chosen.
fn body_specializer<'p>(
    request: BodyRequest<'p>,
    isa: &'p dyn cranelift_codegen::isa::TargetIsa,
) -> RegionSpecializer<'p> {
    RegionSpecializer {
        function_id: request.function_id,
        unit: request.unit,
        helpers: request.helpers,
        fields: request.fields,
        global_reads: request.global_reads,
        facts: request.vm,
        generic: request.generic,
        direct: request.direct,
        frame_captures: request.frame_captures,
        isa,
        entry_fields: &NO_ENTRY_FIELDS,
        number_reads: request.number_reads,
        int_entries: &[],
        number_entries: &[],
        string_entries: &[],
        typed_captures: &[],
        int_captures: &[],
        typed_kinds: &[],
        admitted: request.admitted,
        plan: RegionPlan {
            entry_bounds: true,
            coverage: request.entry.map_or(Coverage::Prefix, Coverage::PrefixFrom),
            completion: Completion::Body,
            views: request.views,
        },
    }
}

/// The scalar entry of `body`'s function, lowered first: the body calls it only where it exists.
/// Returns the scalar ABI it lowers to (`None` where there is no scalar entry) and the entry itself.
fn scalar_entry(
    program: &ResidualProgram,
    body: &RegionSpecializer<'_>,
    entry: Option<usize>,
) -> (Option<scalar::ScalarAbi>, Option<ir::Function>) {
    let abi = scalar::ScalarAbi::of(program, body.function_id, body.unit, body.direct)
        .filter(|_| entry.is_none());
    let scalar = abi.and_then(|abi| {
        scalar::lowered(
            program,
            RegionSpecializer {
                generic: &[],
                facts: VmFacts {
                    scalar: Some(abi),
                    ..body.facts
                },
                plan: scalar::plan(abi),
                ..*body
            },
        )
    });
    (abi, scalar)
}

/// Clears this thread's notes of the last lowering: why it declined, the opcodes it left at, and any mismatch.
pub(super) fn reset_lowering_notes() {
    DECLINED.with(|declined| declined.set(None));
    UNLOWERED.with(|unlowered| unlowered.borrow_mut().clear());
    MISMATCH.with(|mismatch| mismatch.set(false));
}

/// Traces why an ahead body's lowering declined, where the AOT lanes channel is on.
pub(super) fn report_declined_lowering(
    helpers: LaneHelpers,
    function_id: u32,
    unit: &super::super::lane_unit::Unit,
) {
    if helpers == LaneHelpers::Ahead && quench_runtime::trace::Channel::AotLanes.on() {
        let (why, pc) = DECLINED
            .with(|declined| declined.get())
            .unwrap_or(("a decline no note names", usize::MAX));
        let op = unit
            .instructions
            .get(pc)
            .map(|instruction| format!("{:?}", instruction.op()))
            .unwrap_or_default();
        let unlowered = UNLOWERED.with(|unlowered| {
            unlowered
                .borrow()
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(",")
        });
        eprintln!(
            "aot-lanes: function {function_id}: lowering declines: {why} {op} [leaves at {unlowered}]"
        );
    }
}

/// The proven entry lowers the same body with its parameters' entry guards taken as proved (`VmFacts::proven_entry`).
/// It is kept only where it folds exactly the body's Stable facts, which its publication takes once for both.
pub(super) fn proven_lowering(
    program: &ResidualProgram,
    body: &RegionSpecializer<'_>,
    region: &LoweredRegion,
) -> Option<(ir::Function, Box<[Type]>)> {
    let params = program
        .function_get(body.function_id as usize)
        .is_some_and(|function| function.params > 0);
    (body.plan.coverage == Coverage::Prefix && params)
        .then(|| {
            RegionSpecializer {
                facts: VmFacts {
                    proven_entry: true,
                    ..body.facts
                },
                ..*body
            }
            .specialize(program)
            .ok()
        })
        .flatten()
        .filter(|proven| {
            proven.stable == region.stable
                && proven.fault_poll == region.fault_poll
                && proven.hoists_arrays == region.hoists_arrays
                && proven.entry_types.iter().any(|ty| *ty != Type::ANY)
        })
        .map(|proven| (proven.function, proven.entry_types))
}

/// What an ahead lane body reads of its image. Its leaves return their exit words, as a JIT lane's
/// do: a base body is entered only at its start (a record inside it has no resume stub to load
/// its pinned registers), and a base body leaves the same way.
#[derive(Clone, Copy)]
pub(crate) struct AheadLeaves<'a> {
    /// By unit PC, the calls the closed world proves whose records the body reads (`ProvenCall`): one, or one per
    /// function of a method read's closed set (`AotFacts::call_targets`).
    pub(crate) calls: &'a BTreeMap<usize, Vec<ProvenCall>>,
    /// By constant pool slot, the heap value key (`HeapValueRecipe::String`) of each string
    /// constant the unit loads.
    pub(crate) strings: &'a BTreeMap<usize, u32>,
}

/// The position a failed entry contract takes in a lane body's leave set
/// (`LaneExit::Entry`): past every instruction, so it names none of them. A plan with it
/// proves no input contract.
pub(crate) fn entry_leave(unit: &super::super::lane_unit::Unit) -> usize {
    unit.instructions.len()
}

/// The entry block of the native function, its parameters, and the four entry words the entry reads.
pub(super) fn open_entry(
    builder: &mut FunctionBuilder<'_>,
    completion: Completion,
) -> Option<(Vec<ir::Value>, [ir::Value; scalar::ENTRY_WORDS])> {
    let entry_block = builder.create_block();
    builder.append_block_params_for_function_params(entry_block);
    builder.switch_to_block(entry_block);
    let parameters = builder.block_params(entry_block).to_vec();
    let words = scalar::entry_words(builder, completion, &parameters)?;
    Some((parameters, words))
}

/// The loop headers that more than one backedge names. A header with one backedge is entered once.
// HAND-WRITTEN [Operation Jump]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn shared_loop_headers(unit: &super::super::lane_unit::Unit) -> BitSet {
    let mut seen_headers: BitSet = BitSet::with_capacity(unit.instructions.len());
    let mut shared_headers = BitSet::with_capacity(unit.instructions.len());
    for (pc, instruction) in unit.instructions.iter().enumerate() {
        if !matches!(
            crate::compiled::decoded(instruction),
            Some(quench_runtime::staged::Operation::Jump)
        ) {
            continue;
        }
        let target = instruction.jump_target() as usize;
        if target > pc {
            continue;
        }
        if seen_headers.contains(target) {
            shared_headers.insert(target);
        }
        seen_headers.insert(target);
    }
    shared_headers
}

/// The region's block leaders: the entry, each call's alternative (`Lowering::inline_call`), and each handler's block,
/// which the throws it catches enter by edges no jump names. `None` declines a region whose entry is not the caller's.
pub(super) fn region_leaders(
    program: &ResidualProgram,
    function: &quench_runtime::bytecode::Function,
    unit: &super::super::lane_unit::Unit,
    coverage: Coverage,
    completion: Completion,
) -> Option<(BitSet, catches::Catches)> {
    // An alternative of a call's switch starts a block: a callee other than the one before
    // it branches there (`Lowering::inline_call`).
    let mut leaders = leaders(&unit.instructions);
    let entry_pc = coverage.entry();
    if !matches!(
        unit.origins.get(entry_pc),
        Some(super::super::lane_unit::Origin::Caller(_))
    ) {
        declined("the entry is not the caller's", entry_pc);
        return None;
    }
    leaders.insert(entry_pc);
    for alternative in unit.frames.iter().filter_map(|frame| frame.alternative) {
        if alternative < unit.instructions.len() {
            leaders.insert(alternative);
        }
    }
    // A handler's block is entered by the throws it catches, edges no jump names.
    let catches = catches::catch_edges(program, function, unit, coverage, completion);
    for catch in catches.iter().flatten() {
        leaders.insert(catch.target);
    }
    Some((leaders, catches))
}

/// The region's blocks: one per leader, then the leave and stop blocks, which are cold.
pub(super) fn region_blocks(
    builder: &mut FunctionBuilder<'_>,
    leaders: &BitSet,
    len: usize,
) -> (Vec<Option<ir::Block>>, ir::Block, ir::Block) {
    let blocks: Vec<_> = (0..len)
        .map(|pc| leaders.contains(pc).then(|| builder.create_block()))
        .collect();
    let (leave, stop) = (builder.create_block(), builder.create_block());
    builder.append_block_param(leave, types::I32);
    builder.append_block_param(leave, types::I64);
    builder.append_block_param(stop, types::I64);
    builder.set_cold_block(leave);
    builder.set_cold_block(stop);
    (blocks, leave, stop)
}

/// `lower` of a request the tests name field by field, in `RegionSpecializer`'s order: no typed
/// loop arrays, and a unit minted for a test (`admission::test_unit`).
#[cfg(test)]
pub(crate) fn lower_request(
    program: &ResidualProgram,
    function_id: u32,
    unit: &super::super::lane_unit::Unit,
    helpers: LaneHelpers,
    fields: &FieldSites,
    global_reads: &quench_runtime::vm::global_facts::GlobalReads,
    facts: VmFacts<'_>,
    generic: &[usize],
    direct: &DirectSites,
    frame_captures: &[(usize, usize)],
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    entry_fields: &EntryWords,
    number_reads: &[super::super::facts::ObservedRead],
    (int_entries, number_entries, string_entries): (
        &[(Register, IntRange)],
        &[Register],
        &[Register],
    ),
    typed_captures: &[u16],
    int_captures: &[u16],
    coverage: Coverage,
    completion: Completion,
    views: ElementViews,
    entry_bounds: bool,
) -> Option<LoweredRegion> {
    lower(
        program,
        &RegionSpecializer {
            function_id,
            unit,
            helpers,
            fields,
            global_reads,
            facts,
            generic,
            direct,
            frame_captures,
            isa,
            entry_fields,
            number_reads,
            int_entries,
            number_entries,
            string_entries,
            typed_captures,
            int_captures,
            typed_kinds: &[],
            plan: RegionPlan {
                coverage,
                completion,
                views,
                entry_bounds,
            },
            admitted: super::super::admission::test_unit(),
        },
    )
}

/// Build the typed residual and validate every value/CFG edge before publication.
pub(crate) fn lower(
    program: &ResidualProgram,
    request: &RegionSpecializer<'_>,
) -> Option<LoweredRegion> {
    let RegionSpecializer {
        function_id,
        unit,
        helpers,
        isa,
        plan: RegionPlan {
            coverage,
            completion,
            ..
        },
        ..
    } = *request;
    let residual = residual_unit(program, unit, coverage);
    let unit = residual.as_ref().unwrap_or(unit);
    trace_jones(program, unit, function_id, coverage);
    let naming = super::super::NamingSymbols::enter(helpers);
    crate::dispatch_fast::lane_body_stats::lowering_function(function_id);
    let function = program.function_get(function_id as usize)?;
    if !admits_region(
        program,
        function,
        unit,
        completion,
        request.direct,
        request.fields,
    ) {
        return None;
    }
    let mut native = native_function(function_id, completion, isa);
    // The SSA builder's tables come back from the last lowering that finished, which
    // `finalize` left empty; one that gave up drops its context with it.
    let mut builder_context = super::super::jit_backend::builder::take_context();
    let builder = FunctionBuilder::new(&mut native, &mut builder_context);
    let numeric_reads = numeric_number_reads(request, unit);
    let observed =
        super::super::facts::Observed(numeric_reads.as_deref().unwrap_or(request.number_reads));
    let (mut lowering, prepared) =
        begin_lowering(program, request, unit, function, observed, builder)?;
    let initial = lowering.seed_entry_types(request, &prepared);
    lowering.analyze_loops(request, &prepared, initial);
    lowering.link_blocks(&prepared);
    let proven_types = lowering.enter_entry(&prepared)?;
    let mut marks = CensusMarks::enter(&lowering);
    lowering.walk(&prepared, &mut marks);
    lowering.close_poll_latches();
    // A prefix pays for its entry with a loop, or with the calls it runs inlined.
    if matches!(coverage, Coverage::PrefixFrom(_))
        && !lowering.effects.backedge
        && unit.frames.is_empty()
    {
        return None;
    }
    let exits = lowering.complete_region(&mut marks)?;
    if !lowering.region_finishes() {
        return None;
    }
    let mut taken = lowering.take_parts(&prepared);
    let (helpers, fault_poll) = (lowering.inputs.helpers, lowering.values.fault_poll);
    lowering.builder.seal_all_blocks();
    lowering.builder.finalize(isa.frontend_config());
    super::super::jit_backend::builder::keep_context(builder_context);
    optimize_native(&mut native, helpers, prepared.interrupt_owner, &mut taken);
    if naming.folded() {
        declined("a slow path no helper names", usize::MAX);
        return None;
    }
    super::super::checks_certificate::u_jit(function_id, &exits);
    Some(taken.into_region(native, fault_poll, proven_types, exits))
}

/// Names the process statics of the finalized `native`, decides its known branches, and specializes the polls its
/// interrupt `owner` gates on.
pub(super) fn optimize_native(
    native: &mut ir::Function,
    helpers: LaneHelpers,
    owner: Option<ir::Inst>,
    taken: &mut Taken,
) {
    name_process_statics(native, helpers);
    let decided = known_branches::decide(native);
    if clif_census::enabled() {
        eprintln!("QUENCH_CLIF_DECIDED {decided}");
    }
    if let Some(owner) = owner {
        specialize_closed_polls(native, &taken.reentries, &mut taken.polls, owner);
    }
}

/// The unit a loop entry lowers: the rotated residual of its proven condition (`static_loops::specialize`), where it has one.
pub(super) fn residual_unit(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    coverage: Coverage,
) -> Option<super::super::lane_unit::Unit> {
    super::super::static_loops::specialize(program, unit, coverage.entry()).map(|instructions| {
        super::super::lane_unit::Unit {
            instructions,
            origins: unit.origins.clone(),
            frames: unit.frames.clone(),
            markers: unit.markers.clone(),
            caller_registers: unit.caller_registers,
            registers: unit.registers,
            end: unit.end,
        }
    })
}

/// The empty native function of function `function_id`, with its signature and alias regions declared.
pub(super) fn native_function(
    function_id: u32,
    completion: Completion,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> ir::Function {
    let signature = completion.signature(isa.pointer_type(), isa.default_call_conv());
    let mut native = ir::Function::with_name_signature(
        UserFuncName::user(LANE_REGION_NAMESPACE, function_id),
        signature,
    );
    // Every access this lowering emits is tagged with its alias region (`regions::flags`), so the
    // function names them before anything verifies or compiles it (declaring again is a no-op).
    super::super::regions::declare_regions(&mut native);
    native
}

/// The element reads a numeric region types. A numeric region leaves at its calls (`native_calls` is off), so it types none of them.
// HAND-WRITTEN [Operation Call]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn numeric_number_reads(
    request: &RegionSpecializer<'_>,
    unit: &super::super::lane_unit::Unit,
) -> Option<Vec<super::super::facts::ObservedRead>> {
    request.plan.completion.numeric().then(|| {
        request
            .number_reads
            .iter()
            .copied()
            .filter(|read| {
                !unit.instructions.get(read.pc).is_some_and(|instruction| {
                    matches!(
                        crate::compiled::decoded(instruction),
                        Some(quench_runtime::staged::Operation::Call(_))
                    )
                })
            })
            .collect()
    })
}

/// What `lower` derives from its unit before the walk and reads through it: the instructions, the block leaders, the
/// function and its entry.
pub(super) struct Prepared<'a> {
    pub(super) instructions: Vec<WideInstruction>,
    pub(super) leaders: BitSet,
    pub(super) function: &'a quench_runtime::bytecode::Function,
    pub(super) entry_pc: usize,
    pub(super) count: usize,
    pub(super) parameters: Vec<ir::Value>,
    pub(super) interrupt_owner: Option<ir::Inst>,
}

/// The entry words of a region's native function, and what its entry needs: its words and registers, the entry
/// parameters, the linked helpers and the interrupt owner's call.
pub(super) fn entry_values(
    builder: &mut FunctionBuilder<'_>,
    request: &RegionSpecializer<'_>,
    unit: &super::super::lane_unit::Unit,
) -> Option<(Values, Vec<ir::Value>, LaneHelpers, Option<ir::Inst>)> {
    let RegionPlan {
        coverage,
        completion,
        ..
    } = request.plan;
    let (parameters, [context, entry_this, entry_captures, registers_base]) =
        open_entry(builder, completion)?;
    let mut stage = emit(builder);
    let payload = entry_payload(&mut stage, completion.numeric(), context);
    // An image body is linked away from its compile, so a fault poll would name the compiling
    // process's fault address: its back edge polls `context.interrupt` instead (no trapping check).
    let fault_poll = fault_poll_for(request.helpers, coverage, unit);
    let shared_headers = shared_loop_headers(unit);
    let interrupt = super::super::native_interrupt_pointer(builder, context, fault_poll);
    let helpers = linked_helpers(builder, request.helpers, request.isa);
    let interrupt_owner =
        fault_poll.then(|| polls::interrupt_owner_call(builder, helpers, context, request.isa));
    let registers = declare_registers(builder, usize::from(unit.registers));
    let values = Values {
        context,
        payload,
        registers_base,
        entry_words: (entry_this, entry_captures),
        interrupt,
        fault_poll,
        shared_headers,
        registers,
    };
    Some((values, parameters, helpers, interrupt_owner))
}

/// `count` registers, each with its tagged variable declared and no typed variable yet.
pub(super) fn declare_registers(builder: &mut FunctionBuilder<'_>, count: usize) -> Registers {
    Registers {
        tagged: (0..count)
            .map(|_| builder.declare_var(types::I64))
            .collect(),
        int: vec![None; count],
        long: vec![None; count],
        float: vec![None; count],
    }
}

/// The lowering of a region before any of its instructions: the entry's values and blocks, the region's inputs and
/// analyses, and what `lower` reads of its unit.
pub(super) fn begin_lowering<'a, 'f>(
    program: &'a ResidualProgram,
    request: &RegionSpecializer<'a>,
    unit: &'a super::super::lane_unit::Unit,
    function: &'a quench_runtime::bytecode::Function,
    observed: super::super::facts::Observed<'a>,
    mut builder: FunctionBuilder<'f>,
) -> Option<(Lowering<'a, 'f>, Prepared<'a>)> {
    let RegionPlan {
        coverage,
        completion,
        ..
    } = request.plan;
    let (values, parameters, helpers, interrupt_owner) = entry_values(&mut builder, request, unit)?;
    let count = usize::from(unit.registers);
    let live = lane_liveness(program, unit, request.function_id);
    let (leaders, catches) = region_leaders(program, function, unit, coverage, completion)?;
    let (blocks, leave, stop) = region_blocks(&mut builder, &leaders, unit.instructions.len());
    let inputs = lowering_inputs(
        program,
        unit,
        usize::from(function.params),
        helpers,
        observed,
        request,
    );
    let analysis = lowering_analysis(
        &inputs,
        &leaders,
        live,
        catches,
        request.plan,
        blocks,
        (leave, stop),
    );
    let lowering = new_lowering(builder, inputs, analysis, values, count);
    let instructions = unit.instructions.clone();
    Some((
        lowering,
        Prepared {
            instructions,
            leaders,
            function,
            entry_pc: coverage.entry(),
            count,
            parameters,
            interrupt_owner,
        },
    ))
}

/// The region's analyses, which its walk reads: its coverage and views, the liveness and exception edges of its
/// unit, and the demands its blocks make on their registers.
pub(super) fn lowering_analysis<'a>(
    inputs: &Inputs<'a>,
    leaders: &quench_runtime::dataflow::BitSet,
    live: Liveness<'a>,
    catches: catches::Catches,
    plan: RegionPlan,
    blocks: Vec<Option<ir::Block>>,
    (leave, stop): (ir::Block, ir::Block),
) -> Analysis<'a> {
    let RegionPlan {
        coverage,
        completion,
        views,
        entry_bounds,
    } = plan;
    let demands = demand::analyze(inputs.program, inputs.unit, leaders, &live);
    // A static typed region's calls are guarded leaves (`guarded_call_instruction`); here any call-like one is native.
    let native_calls = has_native_calls(inputs, &completion);
    let raises = catches::raises(&catches);
    Analysis {
        coverage,
        completion,
        views,
        entry_bounds,
        live,
        catches,
        raises,
        demands,
        native_calls,
        ranges: int_ranges::IntRanges::new(0),
        facts: Default::default(),
        blocks,
        leave,
        stop,
    }
}

/// The region's inputs from its caller, as `lower` gathers them.
pub(super) fn lowering_inputs<'a>(
    program: &'a ResidualProgram,
    unit: &'a super::super::lane_unit::Unit,
    params: usize,
    helpers: LaneHelpers,
    observed: super::super::facts::Observed<'a>,
    request: &RegionSpecializer<'a>,
) -> Inputs<'a> {
    let RegionSpecializer {
        function_id,
        fields,
        entry_fields,
        int_entries,
        number_entries,
        int_captures,
        global_reads,
        facts: vm,
        generic,
        direct,
        frame_captures,
        ..
    } = *request;
    Inputs {
        program,
        unit,
        function_id,
        params,
        helpers,
        fields,
        entry_fields,
        observed,
        int_entries,
        number_entries,
        int_captures,
        global_reads,
        vm,
        generic,
        direct,
        frame_captures,
    }
}

/// The lowering state of one region before its walk: the builder, the region's inputs, analyses and entry values,
/// and the walk's flow over its `count` registers and unit.
pub(super) fn new_lowering<'a, 'f>(
    builder: FunctionBuilder<'f>,
    inputs: Inputs<'a>,
    analysis: Analysis<'a>,
    values: Values,
    count: usize,
) -> Lowering<'a, 'f> {
    let flow = Flow::new(count, inputs.unit.instructions.len());
    Lowering {
        builder,
        inputs,
        analysis,
        values,
        declared: Declared::default(),
        loops: LoopState::default(),
        hoists: Hoists::default(),
        effects: Effects::default(),
        flow,
    }
}

/// What a lowered region's walk leaves for its publication: its results, polls and facts, taken before the builder finalizes.
pub(super) struct Taken {
    pub(super) number_result: Option<NativeNumberResult>,
    pub(super) summary: Option<TypeSummary>,
    pub(super) native: usize,
    pub(super) hoists_arrays: bool,
    pub(super) polls: smallvec::SmallVec<[ir::Inst; INLINE_EFFECT_EDGES]>,
    pub(super) reentries: smallvec::SmallVec<[ir::Block; INLINE_EFFECT_EDGES]>,
    pub(super) stable: StableFacts,
}

impl Taken {
    /// The region published over its finalized `function`.
    pub(super) fn into_region(
        self,
        function: ir::Function,
        fault_poll: bool,
        entry_types: Box<[Type]>,
        exits: ExitTable,
    ) -> LoweredRegion {
        LoweredRegion {
            function,
            native: self.native,
            fault_poll,
            number_result: self.number_result,
            hoists_arrays: self.hoists_arrays,
            stable: self.stable,
            summary: self.summary,
            entry_types,
            exits,
        }
    }
}

/// The CLIF census's marks over one lowering (`QUENCH_CLIF_CENSUS`): the instructions and blocks emitted so far, which
/// its parts and operations are charged the difference of.
pub(super) struct CensusMarks {
    pub(super) census: Option<clif_census::Census>,
    pub(super) mark: usize,
    pub(super) block_mark: usize,
}

impl CensusMarks {
    /// The marks at the walk's entry, which the census charges to its entry part.
    pub(super) fn enter(lowering: &Lowering<'_, '_>) -> Self {
        let mut census = clif_census::Census::new();
        let mark = lowering.emitted_insts();
        let block_mark = lowering.builder.func.dfg.num_blocks();
        if let Some(census) = census.as_mut() {
            census.part(clif_census::Part::Entry, mark);
        }
        Self {
            census,
            mark,
            block_mark,
        }
    }

    /// Charges `part` what the lowering emitted since the last mark.
    pub(super) fn part(&mut self, lowering: &Lowering<'_, '_>, part: clif_census::Part) {
        if let Some(census) = self.census.as_mut() {
            let now = lowering.emitted_insts();
            census.part(part, now - self.mark);
            self.mark = now;
        }
    }

    /// Charges the edges to the walk's position, and starts the block count of its next operation.
    pub(super) fn edges(&mut self, lowering: &Lowering<'_, '_>) {
        if self.census.is_some() {
            self.part(lowering, clif_census::Part::Edges);
            self.block_mark = lowering.builder.func.dfg.num_blocks();
        }
    }

    /// Charges the operation `instruction` at `pc` what it emitted, and prints its CLIF where it is sampled.
    pub(super) fn operation(
        &mut self,
        lowering: &Lowering<'_, '_>,
        pc: usize,
        instruction: WideInstruction,
    ) {
        let Some(census) = self.census.as_mut() else {
            return;
        };
        let now = lowering.emitted_insts();
        if census.sample(instruction.op()) {
            let insts: Vec<String> = (self.mark..now)
                .map(|index| {
                    format!(
                        "{}",
                        lowering.builder.func.dfg.display_inst(ir::Inst::new(index))
                    )
                })
                .collect();
            eprintln!(
                "QUENCH_CLIF_SAMPLE {:?} pc={pc} n={}\n  {}",
                instruction.op(),
                now - self.mark,
                insts.join("\n  ")
            );
        }
        census.op(instruction.op(), now - self.mark);
        self.mark = now;
        let blocks = lowering.builder.func.dfg.num_blocks();
        census.blocks(instruction.op(), blocks - self.block_mark);
        self.block_mark = blocks;
    }

    /// Charges the tail and reports the census of function `function_id`, with its blocks and opcodes.
    pub(super) fn finish(&mut self, lowering: &Lowering<'_, '_>, function_id: u32) {
        let Some(census) = self.census.as_mut() else {
            return;
        };
        let now = lowering.emitted_insts();
        census.part(clif_census::Part::Tail, now - self.mark);
        census.report(function_id, now);
        let mut opcodes: std::collections::BTreeMap<String, u32> =
            std::collections::BTreeMap::new();
        for index in 0..now {
            *opcodes
                .entry(format!(
                    "{:?}",
                    lowering.builder.func.dfg.insts[ir::Inst::new(index)].opcode()
                ))
                .or_default() += 1;
        }
        let blocks = lowering.builder.func.layout.blocks().count();
        let cold = lowering
            .builder
            .func
            .layout
            .blocks()
            .filter(|block| lowering.builder.func.layout.is_cold(*block))
            .count();
        eprintln!("QUENCH_CLIF_BLOCKS {blocks} {cold}");
        eprintln!(
            "QUENCH_CLIF_OPCODES {}",
            opcodes
                .iter()
                .map(|(name, count)| format!("{name}={count}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
}
