use super::*;

/// Builds the rotated countdown: a counter and checksum loop whose exit tests the counter or the checksum.
// HAND-WRITTEN [emits machine code by hand]
// Why: emits the countdown loop's Cranelift blocks and instructions by hand to exercise the induction rewrite.
// Delete by: the loop should be a staged row's emit projection run through compiled/emit_machine, not hand-built blocks.
fn rotated_countdown_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
    observe_counter: bool,
) -> ir::Function {
    let mut function = ir::Function::with_name_signature(
        UserFuncName::testcase("rotated_counter"),
        word_loop_signature(isa),
    );
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let [entry, header, body, advance, exit] = rotated_loop_blocks(&mut builder, ty);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let words = words_at_width(&mut builder, ty, &args);
    let zero = builder.ins().iconst(ty, 0);
    builder.ins().jump(header, &[words[0].into(), zero.into()]);
    builder.switch_to_block(header);
    let counter = builder.block_params(header)[0];
    let checksum = builder.block_params(header)[1];
    let more = builder.ins().icmp(IntCC::SignedLessThan, counter, words[1]);
    builder.ins().brif(more, body, &[], exit, &[]);
    emit_rotated_step(
        &mut builder,
        observe_counter,
        [counter, checksum],
        words[2],
        [header, body, advance, exit],
    );
    builder.switch_to_block(exit);
    let result = builder.ins().iadd(counter, checksum);
    let result = widen_countdown_word(&mut builder, ty, result);
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

/// Each parameter word at the width `ty`: a 64-bit word passes through, a narrower one is reduced.
// HAND-WRITTEN [emits machine code by hand]
// Why: builds word loads at each width with Cranelift calls by hand, choosing the load width itself.
// Delete by: the width should come from a staged row's emit projection through compiled/emit_machine, so this helper goes.
fn words_at_width(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    args: &[ir::Value],
) -> Vec<ir::Value> {
    let mut words = Vec::new();
    for &value in args {
        words.push(if ty == types::I64 {
            value
        } else {
            builder.ins().ireduce(ty, value)
        });
    }
    words
}

/// Creates the rotated countdown's blocks in order: entry, header, body, advance and exit; the
/// entry takes the function parameters and the header two words.
fn rotated_loop_blocks(builder: &mut FunctionBuilder<'_>, ty: ir::Type) -> [ir::Block; 5] {
    let entry = builder.create_block();
    let header = builder.create_block();
    let body = builder.create_block();
    let advance = builder.create_block();
    let exit = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(header, ty);
    builder.append_block_param(header, ty);
    [entry, header, body, advance, exit]
}

/// Emits the rotated countdown's body and advance: the body leaves to the exit when the stop word
/// matches the observed word, else the advance updates the checksum and counter and jumps back.
fn emit_rotated_step(
    builder: &mut FunctionBuilder<'_>,
    observe_counter: bool,
    [counter, checksum]: [ir::Value; 2],
    stop: ir::Value,
    [header, body, advance, exit]: [ir::Block; 4],
) {
    builder.switch_to_block(body);
    let stopped = builder.ins().icmp(
        IntCC::Equal,
        if observe_counter { counter } else { checksum },
        stop,
    );
    builder.ins().brif(stopped, exit, &[], advance, &[]);
    builder.switch_to_block(advance);
    let updated = if observe_counter {
        builder.ins().bxor(checksum, counter)
    } else {
        builder.ins().iadd_imm_u(checksum, 1)
    };
    let next = builder.ins().iadd_imm_u(counter, 1);
    builder.ins().jump(header, &[next.into(), updated.into()]);
}

/// Checks that a rotated countdown without an observed counter lowers to the shared countdown form.
fn assert_rotated_countdown_converted(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    function: &ir::Function,
    ty: ir::Type,
) {
    let converted = quench_runtime::vm::jit_backend::compile_function_reading(
        function.clone(),
        isa,
        None,
        false,
        |_, native| {
            let cfg = cranelift_codegen::flowgraph::ControlFlowGraph::with_function(native);
            let dom = cranelift_codegen::dominator_tree::DominatorTree::with_function(native, &cfg);
            let mut loops = cranelift_codegen::loop_analysis::LoopAnalysis::new();
            loops.compute(native, &cfg, &dom);
            Ok(native
                .layout
                .blocks()
                .filter(|&block| loops.innermost_loop(block).is_some())
                .flat_map(|block| native.layout.block_insts(block))
                .any(|inst| native.dfg.insts[inst].opcode() == ir::Opcode::Isub))
        },
    )
    .unwrap();
    assert!(
        converted,
        "{ty}: rotated loop must use shared countdown lowering"
    );
}

/// The rotated countdown's reference result: counts or checksums up until the bound or the stop value.
fn rotated_countdown_expected(
    ty: ir::Type,
    observe_counter: bool,
    start: u64,
    bound: u64,
    stop: u64,
) -> u64 {
    let mask = u64::MAX >> (u64::BITS - ty.bits());
    let signed =
        |value: u64| ((value << (u64::BITS - ty.bits())) as i64) >> (u64::BITS - ty.bits());
    let (mut counter, mut checksum) = (start, 0);
    while signed(counter) < signed(bound)
        && (if observe_counter { counter } else { checksum }) != stop
    {
        checksum = if observe_counter {
            checksum ^ counter
        } else {
            checksum.wrapping_add(1) & mask
        };
        counter = counter.wrapping_add(1) & mask;
    }
    counter.wrapping_add(checksum) & mask
}

/// Runs the compiled rotated countdown over starts, bounds and stop values, checking each result.
fn assert_rotated_countdown_results(
    run: unsafe extern "C" fn(u64, u64, u64) -> u64,
    ty: ir::Type,
    observe_counter: bool,
) {
    let sign_bit = 1_u64 << (ty.bits() - 1);
    let mask = u64::MAX >> (u64::BITS - ty.bits());
    for start in [0, 1, sign_bit - 1, sign_bit, sign_bit + 1, mask] {
        for bound in [0, 1, sign_bit - 1, sign_bit, mask] {
            for distance in [0, 1, 17, mask.min(257)] {
                let stop = if observe_counter {
                    start.wrapping_add(distance) & mask
                } else {
                    distance & mask
                };
                assert_eq!(
                    unsafe { run(start, bound, stop) },
                    rotated_countdown_expected(ty, observe_counter, start, bound, stop),
                    "{ty}: start={start:x} bound={bound:x} stop={stop:x}"
                );
            }
        }
    }
}

#[test]
fn rotated_countdown_preserves_empty_loops_and_early_exit_values() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I8, types::I16, types::I32, types::I64] {
        for observe_counter in [false, true] {
            let function = rotated_countdown_function(&*isa, ty, observe_counter);
            if !observe_counter {
                assert_rotated_countdown_converted(&*isa, &function, ty);
            }
            let code = compile_native_function(function, isa.as_ref(), usize::MAX, CodeMemory::new)
                .unwrap();
            let run = unsafe {
                std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64, u64) -> u64>(
                    code.pointer(),
                )
            };
            assert_rotated_countdown_results(run, ty, observe_counter);
        }
    }
}
