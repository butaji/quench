//! Compiled-tier regressions: loop induction.

use super::*;

#[path = "loop_induction/rotated_countdown.rs"]
mod rotated_countdown;

const PREVIOUS_LABEL: u32 = 0;
const NEXT_LABEL: u32 = 1;
const PREVIOUS_USE: u32 = 101;
const NEXT_USE: u32 = 102;
const MAX_EXECUTED_TRIPS: u128 = 257;

/// The ABI of the countdown and rotated loop tests: three word parameters, one word result.
fn word_loop_signature(isa: &dyn cranelift_codegen::isa::TargetIsa) -> Signature {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 3]);
    signature.returns.push(AbiParam::new(types::I64));
    signature
}

/// Builds the countdown loop from `start` by `step` against a bound word, polling an interrupt byte.
fn countdown_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
    start: i64,
    step: i64,
) -> ir::Function {
    let mut function = countdown_skeleton(isa);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let [
        entry,
        header,
        comparison,
        backedge,
        empty,
        done,
        interrupted,
    ] = countdown_loop_blocks(&mut builder, ty);
    builder.switch_to_block(entry);
    builder.set_srcloc(ir::SourceLoc::new(0));
    let args = builder.block_params(entry).to_vec();
    let condition = countdown_condition(step);
    let (initial, bound) =
        emit_countdown_entry(&mut builder, ty, &args, start, condition, header, empty);
    builder.switch_to_block(header);
    let (previous, next) =
        emit_countdown_increment(&mut builder, header, step, args[1], interrupted, comparison);
    emit_countdown_comparison(
        &mut builder,
        condition,
        [next, bound],
        [comparison, backedge, done, header],
    );
    countdown_store_exits(&mut builder, ty, &args, [interrupted, done], previous, next);
    countdown_store_empty(&mut builder, ty, &args, empty, initial);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

/// The comparison that keeps a countdown of `step` looping: a positive step counts up to the
/// bound, a negative one counts down.
fn countdown_condition(step: i64) -> IntCC {
    if step > 0 {
        IntCC::SignedLessThan
    } else {
        IntCC::SignedGreaterThan
    }
}

/// Compares the next counter with the bound in the comparison block, branching to the backedge
/// while it continues and to `done` otherwise; the backedge jumps back to the header with the next
/// counter.
fn emit_countdown_comparison(
    builder: &mut FunctionBuilder<'_>,
    condition: IntCC,
    [next, bound]: [ir::Value; 2],
    [comparison, backedge, done, header]: [ir::Block; 4],
) {
    builder.switch_to_block(comparison);
    let continues = builder.ins().icmp(condition, next, bound);
    builder.ins().brif(continues, backedge, &[], done, &[]);
    builder.switch_to_block(backedge);
    builder.ins().jump(header, &[next.into()]);
}

/// An empty countdown function with debug info collected, under the word-loop signature.
fn countdown_skeleton(isa: &dyn cranelift_codegen::isa::TargetIsa) -> ir::Function {
    let mut function = ir::Function::with_name_signature(
        UserFuncName::testcase("countdown_words"),
        word_loop_signature(isa),
    );
    function.collect_debug_info();
    function
}

/// Creates the countdown's blocks in order: entry, header, comparison, backedge, empty, done and
/// interrupted; the entry takes the function parameters and the header one word.
fn countdown_loop_blocks(builder: &mut FunctionBuilder<'_>, ty: ir::Type) -> [ir::Block; 7] {
    let entry = builder.create_block();
    let header = builder.create_block();
    let comparison = builder.create_block();
    let backedge = builder.create_block();
    let empty = builder.create_block();
    let done = builder.create_block();
    let interrupted = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(header, ty);
    [
        entry,
        header,
        comparison,
        backedge,
        empty,
        done,
        interrupted,
    ]
}

/// Emits the entry's test of the start against the bound: enters the header with the start when
/// the loop runs, else goes to the empty block. Returns the start and the bound words.
fn emit_countdown_entry(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    args: &[ir::Value],
    start: i64,
    condition: IntCC,
    header: ir::Block,
    empty: ir::Block,
) -> (ir::Value, ir::Value) {
    let bound = if ty == types::I64 {
        args[0]
    } else {
        builder.ins().ireduce(ty, args[0])
    };
    let initial = builder.ins().iconst(ty, start);
    let enters = builder.ins().icmp(condition, initial, bound);
    builder
        .ins()
        .brif(enters, header, &[initial.into()], empty, &[]);
    (initial, bound)
}

/// Labels the header's counter word and its increment, then leaves to the interrupted block when the
/// stop flag is set, else goes on to the comparison. Returns the previous and next counter words.
fn emit_countdown_increment(
    builder: &mut FunctionBuilder<'_>,
    header: ir::Block,
    step: i64,
    flag: ir::Value,
    interrupted: ir::Block,
    comparison: ir::Block,
) -> (ir::Value, ir::Value) {
    let previous = builder.block_params(header)[0];
    builder.set_val_label(previous, ir::ValueLabel::from_u32(PREVIOUS_LABEL));
    let next = builder.ins().iadd_imm_u(previous, step);
    builder.set_val_label(next, ir::ValueLabel::from_u32(NEXT_LABEL));
    let requested = builder
        .ins()
        .atomic_load(types::I8, MemFlagsData::trusted(), flag);
    builder
        .ins()
        .brif(requested, interrupted, &[], comparison, &[]);
    (previous, next)
}

/// Widens a countdown word to the 64-bit result width; I64 words pass through unchanged.
fn widen_countdown_word(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    value: ir::Value,
) -> ir::Value {
    if ty == types::I64 {
        value
    } else {
        builder.ins().uextend(types::I64, value)
    }
}

/// Stores the previous and next counter words through the output cells on each interrupt or exit edge.
fn countdown_store_exits(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    args: &[ir::Value],
    exits: [ir::Block; 2],
    previous: ir::Value,
    next: ir::Value,
) {
    for block in exits {
        builder.switch_to_block(block);
        builder.set_srcloc(ir::SourceLoc::new(PREVIOUS_USE));
        let old = widen_countdown_word(builder, ty, previous);
        builder
            .ins()
            .store(MemFlagsData::trusted(), old, args[2], 0);
        builder.set_srcloc(ir::SourceLoc::new(NEXT_USE));
        let new = widen_countdown_word(builder, ty, next);
        builder.ins().store(
            MemFlagsData::trusted(),
            new,
            args[2],
            std::mem::size_of::<u64>() as i32,
        );
        builder.set_srcloc(ir::SourceLoc::new(0));
        builder.ins().return_(&[new]);
    }
}

/// Stores the untouched start word through both output cells on the empty-loop edge.
fn countdown_store_empty(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    args: &[ir::Value],
    empty: ir::Block,
    initial: ir::Value,
) {
    builder.switch_to_block(empty);
    let initial = widen_countdown_word(builder, ty, initial);
    builder
        .ins()
        .store(MemFlagsData::trusted(), initial, args[2], 0);
    builder.ins().store(
        MemFlagsData::trusted(),
        initial,
        args[2],
        std::mem::size_of::<u64>() as i32,
    );
    builder.ins().return_(&[initial]);
}

/// Checks that every checkpointed use of the counter words lies inside the label's value range.
fn assert_countdown_value_labels(
    compiler: &cranelift_codegen::Context,
    code: &cranelift_codegen::CompiledCode,
    ty: ir::Type,
    start: i64,
) {
    for (label, location) in [(PREVIOUS_LABEL, PREVIOUS_USE), (NEXT_LABEL, NEXT_USE)] {
        let uses: Vec<_> = code
            .buffer
            .get_srclocs_sorted()
            .iter()
            .filter(|source| {
                source.loc == ir::MaybeRelSourceLoc::abs(ir::SourceLoc::new(location))
                    && source.start < source.end
            })
            .collect();
        if uses.is_empty() {
            continue;
        }
        let ranges = code
            .value_labels_ranges
            .get(&ir::ValueLabel::from_u32(label))
            .unwrap_or_else(|| {
                panic!(
                    "{ty} start{start} missing label{label}: {:?}\n{}",
                    compiler.func.dfg.values_labels, compiler.func
                )
            });
        for source in uses {
            assert!(
                ranges
                    .iter()
                    .any(|range| range.start <= source.start && source.start < range.end),
                "{ty} start{start} label{label} at{}: {ranges:?}",
                source.start
            );
        }
    }
}

/// Checks the countdown loop's induction shape and reports whether it was optimized to a single subtract.
fn countdown_loop_is_optimized(native: &ir::Function, start: i64, step: i64, min: i64) -> bool {
    let cfg = cranelift_codegen::flowgraph::ControlFlowGraph::with_function(native);
    let dom = cranelift_codegen::dominator_tree::DominatorTree::with_function(native, &cfg);
    let mut loops = cranelift_codegen::loop_analysis::LoopAnalysis::new();
    loops.compute(native, &cfg, &dom);
    let hot: Vec<_> = native
        .layout
        .blocks()
        .filter(|block| loops.innermost_loop(*block).is_some())
        .flat_map(|block| native.layout.block_insts(block))
        .collect();
    let countdown = hot
        .iter()
        .filter(|inst| native.dfg.insts[**inst].opcode() == ir::Opcode::Isub)
        .count();
    if start == 0 || (step > 0 && start == min) {
        assert_eq!(countdown, 1, "{native}");
    }
    if countdown != 0 {
        assert_eq!(countdown, 1, "{native}");
        assert!(
            !hot.iter().any(|inst| matches!(
                native.dfg.insts[*inst],
                ir::InstructionData::IntCompare {
                    cond: IntCC::SignedLessThan
                        | IntCC::SignedGreaterThanOrEqual
                        | IntCC::SignedGreaterThan
                        | IntCC::SignedLessThanOrEqual,
                    ..
                }
            )),
            "{native}"
        );
    }
    countdown != 0
}

/// The bounds to exercise: every value for I8, otherwise the edges and neighbours of the start.
fn countdown_bounds(ty: ir::Type, start: i64, min: i64, max: i64) -> Vec<i64> {
    if ty == types::I8 {
        (min..=max).collect()
    } else {
        [
            min,
            start.saturating_sub(17),
            start.saturating_sub(2),
            start.saturating_sub(1),
            start,
            start.saturating_add(1),
            start.saturating_add(2),
            start.saturating_add(17),
            max,
        ]
        .into_iter()
        .filter(|bound| *bound >= min && *bound <= max)
        .collect()
    }
}

/// The result word and the previous counter word that a countdown with these bounds and requests
/// must leave: an empty loop keeps the start, a requested stop takes one step, else the bound.
fn countdown_outcome(start: i64, step: i64, bound: i64, requested: u8, enters: bool) -> (i64, i64) {
    let expected = if !enters {
        start
    } else if requested != 0 {
        start + step
    } else {
        bound
    };
    let previous = if !enters || requested != 0 {
        start
    } else {
        bound - step
    };
    (expected, previous)
}

/// The compiled countdown's entry: a word, a live atomic byte, and two writable word cells in; one
/// word out.
fn countdown_entry(
    memory: &CodeMemory,
) -> unsafe extern "C" fn(u64, *const std::sync::atomic::AtomicU8, *mut u64) -> u64 {
    // SAFETY: the verified ABI takes a word, a live atomic byte,
    // and two writable word cells, returning one word.
    unsafe {
        std::mem::transmute::<
            *mut u8,
            unsafe extern "C" fn(u64, *const std::sync::atomic::AtomicU8, *mut u64) -> u64,
        >(memory.pointer())
    }
}

/// Runs the compiled countdown over its bounds and requests, checking the result word and both cells.
fn run_countdown_bounds(
    memory: &CodeMemory,
    ty: ir::Type,
    start: i64,
    step: i64,
    min: i64,
    max: i64,
    mask: u64,
) -> usize {
    use std::sync::atomic::AtomicU8;
    let run = countdown_entry(memory);
    let mut executions = 0;
    for bound in countdown_bounds(ty, start, min, max) {
        for requested in [0_u8, 1] {
            let distance =
                ((i128::from(bound) - i128::from(start)) * i128::from(step)).max(0) as u128;
            let enters = distance != 0;
            if requested == 0 && distance > MAX_EXECUTED_TRIPS {
                continue;
            }
            let (expected, previous) = countdown_outcome(start, step, bound, requested, enters);
            let flag = AtomicU8::new(requested);
            let mut cells = [0_u64; 2];
            assert_eq!(
                unsafe { run(bound as u64 & mask, &flag, cells.as_mut_ptr()) },
                expected as u64 & mask,
                "{ty} start{start} bound{bound} step{step} request{requested}"
            );
            assert_eq!(cells, [previous as u64 & mask, expected as u64 & mask]);
            executions += 1;
        }
    }
    executions
}

/// The smallest and largest signed values of a `width`-bit word.
fn signed_width_bounds(width: u32) -> (i64, i64) {
    let min = if width == i64::BITS {
        i64::MIN
    } else {
        -(1_i64 << (width - 1))
    };
    let max = if width == i64::BITS {
        i64::MAX
    } else {
        (1_i64 << (width - 1)) - 1
    };
    (min, max)
}

#[test]
fn countdown_induction_preserves_words_checkpoints_and_labels() {
    use cranelift_codegen::settings::Configurable;
    let mut flags = cranelift_codegen::settings::builder();
    flags.set("opt_level", "speed").unwrap();
    flags.set("enable_verifier", "true").unwrap();
    flags.set("machine_code_cfg_info", "true").unwrap();
    let isa = cranelift_native::builder()
        .unwrap()
        .finish(cranelift_codegen::settings::Flags::new(flags))
        .unwrap();
    let mut executions = 0;
    let mut optimized = 0;
    for ty in [types::I8, types::I16, types::I32, types::I64] {
        let width = ty.bits();
        let mask = u64::MAX >> (u64::BITS - width);
        let (min, max) = signed_width_bounds(width);
        let starts: Vec<_> = if ty == types::I8 {
            (min..=max).collect()
        } else {
            vec![min, min + 1, -7, -1, 0, 1, max - 17, max - 1]
        };
        for step in [1_i64, -1] {
            for &start in &starts {
                let function = countdown_function(&*isa, ty, start, step);
                let mut compiler = cranelift_codegen::Context::for_function(function);
                compiler.compile(&*isa, &mut Default::default()).unwrap();
                let code = compiler.compiled_code().unwrap();
                let memory = CodeMemory::new(code.buffer.data()).unwrap();
                assert_countdown_value_labels(&compiler, code, ty, start);
                if countdown_loop_is_optimized(&compiler.func, start, step, min) {
                    optimized += 1;
                }
                executions += run_countdown_bounds(&memory, ty, start, step, min, max, mask);
            }
        }
    }
    assert!(executions >= (1_usize << u8::BITS) * (1_usize << u8::BITS) * 4);
    assert!(
        optimized >= 3 * 4,
        "each width must optimize both directions from zero and increasing from signed minimum"
    );
}

#[test]
fn scalar_core_binds_poll_pointer_before_loop_but_keeps_atomic_reads() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let signature = native_entry_signature(isa.pointer_type(), isa.default_call_conv());
    let mut native =
        ir::Function::with_name_signature(UserFuncName::testcase("bound_poll"), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut native, &mut context);
    let entry = builder.create_block();
    let header = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let activation = builder.block_params(entry)[0];
    // The old address establishes fault-poll availability, not executable identity.
    let interrupt = quench_runtime::ExecutionInterrupt::default();
    let Some(address) = poll_address(&interrupt) else {
        return;
    };
    let mut core = RegionCore::new(builder, activation, Some(address));
    core.ins().jump(header, &[]);
    core.switch_to_block(header);
    core.interrupt_safepoint();
    core.interrupt_safepoint();
    core.ins().jump(header, &[]);
    core.seal_all_blocks();
    core.into_builder().finalize(isa.frontend_config());
    cranelift_codegen::verify_function(&native, &*isa).unwrap();
    let owners: Vec<_> = native.layout.block_insts(entry).filter(|&inst| matches!(native.dfg.insts[inst], ir::InstructionData::Load { arg, offset, .. }
            if arg == activation && i32::from(offset) == std::mem::offset_of!(CallContext, head.poll_start) as i32)).map(|inst| native.dfg.inst_results(inst)[0]).collect();
    assert_eq!(
        owners.len(),
        1,
        "bind the activation's pointer once before the loop"
    );
    let polls: Vec<_> = native
        .layout
        .block_insts(header)
        .filter(|&inst| native.dfg.insts[inst].opcode() == ir::Opcode::AtomicLoad)
        .collect();
    assert_eq!(
        polls.len(),
        2,
        "poll reads must remain separate observable operations"
    );
    for inst in polls {
        assert_eq!(native.dfg.inst_args(inst), &[owners[0]]);
    }
}

#[path = "loop_induction/sparse_analysis.rs"]
mod sparse_analysis;
