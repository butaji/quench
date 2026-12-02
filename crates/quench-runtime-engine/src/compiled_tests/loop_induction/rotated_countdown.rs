use super::*;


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

