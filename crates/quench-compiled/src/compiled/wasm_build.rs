//! Building Wasm functions: the Cranelift function of each planned function, ready to compile.

use super::*;
use quench_runtime::staged::emitted_words;
#[path = "wasm_build/body.rs"]
mod body;
use body::*;

/// The entry's parameter slots for its length, its argument words and its output.
const LENGTH_PARAM: usize = 2;
const ARGS_PARAM: usize = 3;
const OUT_PARAM: usize = 4;
/// The bytes of one entry word.
const ENTRY_WORD_BYTES: usize = 8;

impl<'a> Analysis<'a> {
    /// The Cranelift function of `index` with `plan`, ready for `compile_built`; `None` when
    /// a construct has no lowering.
    pub(super) fn build_function(
        &self,
        isa: &dyn quench_emit::codegen::isa::TargetIsa,
        index: usize,
        plan: &Plan,
        plans: &[Option<Plan>],
        guarded: bool,
        fixed_base: Option<i32>,
        reference_site_ids: &'a [(usize, usize)],
        diagnostics: Diagnostics,
    ) -> Option<ir::Function> {
        build_body(BodyRequest {
            analysis: self,
            index,
            plan,
            plans,
            guarded,
            fixed_base,
            reference_site_ids,
            diagnostics,
            isa,
        })
    }

    /// The C entry of `index`: unpack arguments, call through the table and
    /// store the result.
    /// The native entry of function `index` with `plan`: the trampoline a VM call enters,
    /// which loads the arguments and calls the body through the table. Built here and
    /// compiled beside the body (`compile_built_functions`), as it reads nothing but these.
    pub(super) fn build_entry(
        &self,
        isa: &dyn quench_emit::codegen::isa::TargetIsa,
        index: usize,
        plan: &Plan,
        memory: MemoryArguments,
    ) -> ir::Function {
        let call_conv = isa.default_call_conv();
        let signature = native_entry_signature(isa.pointer_type(), call_conv);
        let mut func = ir::Function::with_name_signature(
            UserFuncName::user(ENTRY_NAMESPACE, index as u32),
            signature,
        );
        let mut builder_context = quench_emit::jit_backend::builder::take_context();
        let mut builder = Builder::new(&mut func, &mut builder_context);
        let (block, parameters) = quench_emit::jit_backend::builder::enter(&mut builder);
        builder.seal_block(block);
        let (context, base, length, args, out) = (
            parameters[0],
            parameters[1],
            parameters[LENGTH_PARAM],
            parameters[ARGS_PARAM],
            parameters[OUT_PARAM],
        );
        emit_entry(
            &mut builder,
            index,
            plan,
            memory,
            (context, base, length, args, out),
        );
        builder.finalize(isa.frontend_config());
        quench_emit::jit_backend::builder::keep_context(builder_context);
        func
    }
}

/// Enters the body's entry block: returns its parameters, with the base and the length (when the
/// memory's length is passed) as the body's arguments.
fn enter_body(
    builder: &mut Builder<'_>,
    memory: MemoryArguments,
    fixed_base: Option<i32>,
) -> (Vec<ir::Value>, ir::Value, Option<ir::Value>) {
    use quench_runtime::staged::machine::Lane;
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.seal_block(entry);
    let parameters = builder.block_params(entry).to_vec();
    let mut passed = parameters[1..].iter().copied();
    // A constant base folds into each access's addressing mode and
    // frees the register a parameter would occupy.
    let base = match fixed_base {
        Some(fixed) => emitted_words::constant(
            builder,
            Lane::I64,
            i64::from(fixed),
        ),
        None => passed.next().expect("a passed base"),
    };
    let length = memory
        .length
        .then(|| passed.next().expect("a passed length"));
    (parameters, base, length)
}

/// The alias region of each `Region` in this function.
fn alias_regions(builder: &mut Builder<'_>) -> [ir::AliasRegion; Region::COUNT] {
    Region::ALL.map(|region| {
        builder.declare_alias_region(ir::AliasRegionData {
            user_id: region as u32,
            description: format!("{region:?}").into(),
        })
    })
}

/// The inputs of one function's Cranelift body.
struct BodyRequest<'a> {
    analysis: &'a Analysis<'a>,
    index: usize,
    plan: &'a Plan,
    plans: &'a [Option<Plan>],
    guarded: bool,
    fixed_base: Option<i32>,
    reference_site_ids: &'a [(usize, usize)],
    diagnostics: Diagnostics,
    isa: &'a dyn quench_emit::codegen::isa::TargetIsa,
}

/// The parts that an emitter of one function's body is built from.
struct BodyEmitterParts<'a, 'b> {
    analysis: &'a Analysis<'a>,
    builder: Builder<'b>,
    context: ir::Value,
    guarded: bool,
    regions: [ir::AliasRegion; Region::COUNT],
    plan: &'a Plan,
    plans: &'a [Option<Plan>],
    reference_site_ids: &'a [(usize, usize)],
    diagnostics: Diagnostics,
    base: ir::Value,
    length: Option<ir::Value>,
    grows: bool,
    memory: MemoryArguments,
    call_conv: quench_emit::codegen::isa::CallConv,
    instructions: &'a [WideInstruction],
    selectors: Vec<Register>,
    unrolled: Vec<Option<UnrolledLoop>>,
}

/// The emitter of one function's body, over the builder it takes over.
fn body_emitter<'a, 'b>(mut parts: BodyEmitterParts<'a, 'b>) -> Emitter<'a, 'b> {
    parts.builder.set_callout_call_conv(parts.call_conv);
    Emitter {
        guarded: parts.guarded,
        regions: parts.regions,
        analysis: parts.analysis,
        body: emitter_body(parts.builder, parts.context, parts.analysis),
        plan: parts.plan,
        blocks: vec![None; parts.instructions.len()],
        reference_site_ids: parts.reference_site_ids,
        diagnostics: parts.diagnostics,
        base: parts.base,
        length: parts.length,
        grows: parts.grows,
        memory: parts.memory,
        callees: vec![None; parts.plans.len()],
        callout_signature: None,
        plans: parts.plans,
        call_conv: parts.call_conv,
        instructions: parts.instructions,
        selectors: parts.selectors,
        known: Vec::new(),
        threads: Vec::new(),
        pending: Vec::new(),
        redirect: None,
        threading: true,
        unrolled: parts.unrolled,
        backedge: None,
        pending_copies: Vec::new(),
        vectors: Vec::new(),
        simd_words: None,
        indirect: None,
        checked_row: None,
        roots: &[],
        pc: 0,
    }
}

/// The body that an emitter takes over from `builder`, polling at the VM's interrupt.
fn emitter_body<'b>(
    builder: Builder<'b>,
    context: ir::Value,
    analysis: &Analysis<'_>,
) -> Body<'b> {
    Body::new(
        builder,
        context,
        poll_address(&analysis.vm.execution.interrupt),
        Int32Extension::Zero,
    )
}

/// The instructions of a function's body widened, with its branch-table selectors and the loops to
/// unroll (when the body unrolls them).
fn body_instructions(
    function: &Function,
    plan: &Plan,
    unrolls: bool,
) -> (Vec<WideInstruction>, Vec<Register>, Vec<Option<UnrolledLoop>>) {
    let instructions: Vec<WideInstruction> = function
        .code
        .iter()
        .map(|packed| function.widened(*packed))
        .collect();
    let selectors = table_selectors(&instructions, plan);
    let unrolled = if unrolls {
        unrollable_loops(&instructions, plan)
    } else {
        vec![None; instructions.len()]
    };
    (instructions, selectors, unrolled)
}

/// Emits the body's parameters, its stack check, its entry jump and blocks, and every reachable
/// instruction. Returns whether the function falls off its end, which no body may do.
fn emit_body(emitter: &mut Emitter<'_, '_>, function: &Function, parameters: &[ir::Value]) -> bool {
    let (code, plan, instructions) = (emitter.analysis.code, emitter.plan, emitter.instructions);
    let context = parameters[0];
    let wasm_parameters = &parameters[1 + emitter.memory.count()..];
    zero_registers(emitter, code, function);
    write_parameters(emitter, function, plan, wasm_parameters);
    // Each activation that calls checks the stack it may still use and polls for an
    // interrupt: unbounded depth and unbounded time both need a call (or a back edge, which
    // polls itself). A leaf (`is_leaf`) runs bounded on one small frame, under the margin its
    // caller's check left, so it enters with neither.
    let leaf = is_leaf(instructions, plan, function.registers);
    if !leaf {
        stack_check(emitter, context);
    }
    emitter.known.clear();
    emitter.jump(0, !leaf);
    create_jump_blocks(emitter, plan, instructions);
    emit_instructions(emitter, function, plan, instructions)
}

/// The registers some branch table dispatches on, sorted and without repeats.
fn table_selectors(instructions: &[WideInstruction], plan: &Plan) -> Vec<Register> {
    let mut selectors: Vec<Register> = instructions
        .iter()
        .enumerate()
        .filter(|(pc, instruction)| {
            plan.reachable(*pc)
                && matches!(
                    Step::of(instruction.op(), instruction.imm()),
                    Some(Step::Flow(Flow::Table))
                )
        })
        .map(|(_, instruction)| instruction.register_a())
        .collect();
    selectors.sort_unstable();
    selectors.dedup();
    selectors
}

/// Writes the i32 and i64 zeros of the registers an entry may read before writing, and the locals.
fn zero_registers(emitter: &mut Emitter<'_, '_>, code: &ResidualProgram, function: &Function) {
    // Registers start at i32 zero, as an activation's register file does, where an entry may
    // read them before writing (`entry_fill`), and the locals. Any other register is written
    // before a read on every path, so it needs no zero.
    let zeroed = crate::compiled::lane_words::entry_fill(code, function);
    for register in
        (0..zeroed).chain(function.registers..function.registers.saturating_add(function.locals))
    {
        emitter.write_constant(Register::from_raw(register), Kind::I32, 0);
        emitter.write_constant(Register::from_raw(register), Kind::I64, 0);
    }
}

/// Writes the parameters, from the function's entry values, into their registers.
fn write_parameters(
    emitter: &mut Emitter<'_, '_>,
    function: &Function,
    plan: &Plan,
    wasm_parameters: &[ir::Value],
) {
    let parameter_base = function.parameter_registers.expect("planned");
    for (offset, ty) in plan.params.iter().enumerate() {
        let kind = Kind::of(*ty).expect("planned");
        emitter.write(
            parameter_base.offset(offset as u16),
            kind,
            wasm_parameters[offset],
        );
    }
}

/// Checks the stack an activation that calls may still use, trapping when it is exhausted.
fn stack_check(emitter: &mut Emitter<'_, '_>, context: ir::Value) {
    let exhausted =
        emitted_words::stack_exhausted(emitter.machine(), invariant(), context, CONTEXT_STACK_LIMIT);
    emitter.machine().trap_if(exhausted, quench_runtime::WasmTrap::CallStackExhausted);
}

/// Creates the block of every reachable jump target, and of every catch, before emission so a
/// backward jump finds its target's block already placed.
fn create_jump_blocks(
    emitter: &mut Emitter<'_, '_>,
    plan: &Plan,
    instructions: &[WideInstruction],
) {
    // Every jump target starts a block, created before emission so a
    // backward jump finds its target's block already placed.
    for (pc, instruction) in instructions.iter().copied().enumerate() {
        if !plan.reachable(pc) {
            continue;
        }
        let targets = match instruction.op().control_flow_layout() {
            ControlFlowLayout::BranchTable => {
                quench_runtime::bytecode::branch_table_entries(pc, instruction)
                    .map(|entry| instructions[entry].jump_target() as usize)
                    .collect()
            }
            ControlFlowLayout::Jump | ControlFlowLayout::ConditionalJump => {
                vec![instruction.jump_target() as usize, pc + 1]
            }
            _ => vec![],
        };
        for target in targets {
            if target < instructions.len() && plan.reachable(target) {
                emitter.block(target);
            }
        }
        if let Some(catch) = plan.catches[pc] {
            emitter.block(catch.target);
        }
    }
}

/// Emits every reachable instruction in order, starting a block at each leader. Returns whether the
/// last emitted instruction left its block open, which is a function that falls off its end.
fn emit_instructions(
    emitter: &mut Emitter<'_, '_>,
    function: &Function,
    plan: &Plan,
    instructions: &[WideInstruction],
) -> bool {
    let mut open = false;
    for (pc, instruction) in instructions.iter().copied().enumerate() {
        if !plan.reachable(pc) {
            open = false;
            continue;
        }
        let is_leader = emitter.blocks[pc].is_some() || !open;
        if is_leader {
            emitter.known.clear();
            let block = emitter.block(pc);
            if open {
                emitted_words::goto(emitter.machine(), block, &[]);
            }
            emitter.body.core.builder.switch_to_block(block);
        }
        open = emitter.latch(function, pc, instruction);
        // Copies of an unrolled body follow its latch in the layout, so a loop that runs a few
        // iterations stays in one stretch of code.
        for (block, unrolled, latch, next) in std::mem::take(&mut emitter.pending_copies) {
            emitter.emit_unrolled_copy(function, block, unrolled, latch, next);
        }
        // A later jump may target the next instruction; give it a block
        // now so falling into it stays explicit.
        if open && emitter.blocks.get(pc + 1).is_some_and(Option::is_some) {
            let next = emitter.block(pc + 1);
            emitted_words::goto(emitter.machine(), next, &[]);
            open = false;
        }
    }
    open
}

/// Emits the threaded copies, the traps and the function's seal and finalization.
fn finish_body(
    mut emitter: Emitter<'_, '_>,
    function: &Function,
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
) {
    emitter.threading = false;
    for (block, thread) in std::mem::take(&mut emitter.pending) {
        emitter.emit_thread(function, block, &thread);
    }
    emitter.finish_traps();
    emitter.body.core.builder.seal_all_blocks();
    emitter.body.into_builder().finalize(isa.frontend_config());
}

/// The entry's body: calls the function `index` through the table with the context, the memory
/// arguments and the loaded parameters, then stores its result at `out` and leaves with its status.
fn emit_entry(
    builder: &mut Builder<'_>,
    index: usize,
    plan: &Plan,
    memory: MemoryArguments,
    (context, base, length, args, out): (ir::Value, ir::Value, ir::Value, ir::Value, ir::Value),
) {
    let target_signature = builder.import_signature(internal_signature(
        memory,
        &plan.params,
        plan.result,
        BODY_CALL_CONV,
    ));
    let results = call_entry_body(
        builder,
        index,
        plan,
        memory,
        target_signature,
        (context, base, length, args),
    );
    store_entry_outputs(builder, plan, out, &results);
}

/// Calls the body of function `index` through its table entry with the entry's arguments, which it
/// loads from `args` and widens to the body's lanes, and returns the body's results.
fn call_entry_body(
    builder: &mut Builder<'_>,
    index: usize,
    plan: &Plan,
    memory: MemoryArguments,
    target_signature: ir::SigRef,
    (context, base, length, args): (ir::Value, ir::Value, ir::Value, ir::Value),
) -> Vec<ir::Value> {
    use quench_runtime::staged::machine::Lane;
    let wide_context = builder.func().dfg.value_type(context) == types::I64;
    let mut stage = object_slots::emit(builder);
    let context = if wide_context {
        context
    } else {
        emitted_words::zero_extend(stage.machine(), context)
    };
    let lanes: Vec<Lane> = plan
        .params
        .iter()
        .map(|ty| Kind::of(*ty).expect("planned").lane())
        .collect();
    let mut call_args = vec![context];
    call_args.extend(memory.select(base, length));
    call_args.extend(emitted_words::load_arguments(
        stage.machine(),
        MemFlagsData::trusted(),
        args,
        ENTRY_WORD_BYTES as i32,
        &lanes,
    ));
    let table = emitted_words::load(
        stage.machine(),
        Lane::I64,
        MemFlagsData::trusted(),
        context,
        CONTEXT_TABLE,
    );
    emitted_words::body_results(
        stage.machine(),
        target_signature,
        table,
        MemFlagsData::trusted(),
        crate::compiled::slow_paths::EngineEntry::WasmFunctionEntry,
        (index * ENTRY_WORD_BYTES) as i32,
        &call_args,
    )
}

/// Stores the body's result into the entry's output, when the function has one, and leaves with the
/// body's status.
fn store_entry_outputs(builder: &mut Builder<'_>, plan: &Plan, out: ir::Value, results: &[ir::Value]) {
    let mut stage = object_slots::emit(builder);
    if let Some(ty) = plan.result {
        emitted_words::store_result(
            stage.machine(),
            MemFlagsData::trusted(),
            out,
            results[1],
            Kind::of(ty).expect("planned") == Kind::I32,
        );
    }
    emitted_words::leave_narrowed_status(stage.machine(), results[0]);
}
