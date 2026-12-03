use super::*;

/// Emits both shared-constant loops, one per arm, each with its own header and body.
fn emit_constant_arms(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    args: &[ir::Value],
    headers: [ir::Block; 2],
    bodies: [ir::Block; 2],
    exit: ir::Block,
) {
    for arm in 0..headers.len() {
        shared_constant_arm(builder, ty, args, arm, headers[arm], bodies[arm], exit);
    }
}

/// Creates the blocks of the two shared-constant loops: the entry, the choice between the arms, each
/// arm's header and body, and the exit; the entry and headers take their parameters.
fn shared_constant_blocks(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
) -> (
    ir::Block,
    ir::Block,
    [ir::Block; 2],
    [ir::Block; 2],
    ir::Block,
) {
    let entry = builder.create_block();
    let choose = builder.create_block();
    let headers = [builder.create_block(), builder.create_block()];
    let bodies = [builder.create_block(), builder.create_block()];
    let exit = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    for header in headers {
        builder.append_block_param(header, ty);
        builder.append_block_param(header, types::I64);
    }
    builder.append_block_param(exit, ty);
    (entry, choose, headers, bodies, exit)
}

/// Emits one shared-constant loop: a header that exits early on the stop flag, and a body that stores the updated word.
// HAND-WRITTEN [emits machine code by hand]
// Why: hand-emits one constant arm that jumps from the header into the body.
// Delete by: the constant row's Emit projection through compiled/emit_machine should own this arm.
/// Leaves the loop at `exit` with `previous` when the stop flag `flag` is set, else enters `body`.
pub(super) fn branch_on_stop(
    builder: &mut FunctionBuilder<'_>,
    (exit, body): (ir::Block, ir::Block),
    previous: ir::Value,
    flag: ir::Value,
) {
    let stop = builder
        .ins()
        .atomic_load(types::I8, MemFlagsData::trusted(), flag);
    builder
        .ins()
        .brif(stop, exit, &[previous.into()], body, &[]);
}

fn shared_constant_arm(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    args: &[ir::Value],
    arm: usize,
    header: ir::Block,
    body: ir::Block,
    exit: ir::Block,
) {
    builder.switch_to_block(header);
    let previous = builder.block_params(header)[0];
    let count = builder.block_params(header)[1];
    branch_on_stop(builder, (exit, body), previous, args[3]);
    builder.switch_to_block(body);
    let feedback = builder.ins().iconst(ty, FEEDBACK as i64);
    let next = if arm == 0 {
        builder.ins().bxor(previous, feedback)
    } else {
        builder.ins().iadd(previous, feedback)
    };
    let observed = widen_to_word(builder, ty, next);
    builder
        .ins()
        .store(MemFlagsData::trusted(), observed, args[4], 0);
    let remaining = builder.ins().iadd_imm_s(count, -1);
    builder.ins().brif(
        remaining,
        header,
        &[next.into(), remaining.into()],
        exit,
        &[next.into()],
    );
}

/// Finds the feedback literals with a live use, and the blocks that use each one.
fn shared_literal_uses(native: &ir::Function) -> Vec<(ir::Block, Vec<ir::Block>)> {
    native.layout.blocks().flat_map(|block| native.layout.block_insts(block).map(move |inst| (block, inst)))
        .filter_map(|(block, inst)| {
            if !matches!(native.dfg.insts[inst], ir::InstructionData::UnaryImm { opcode: ir::Opcode::Iconst, imm }
                if imm.bits() as u64 == FEEDBACK) { return None; }
            let value = native.dfg.first_result(inst);
            let uses: Vec<_> = native.layout.blocks().flat_map(|block| native.layout.block_insts(block).map(move |inst| (block, inst)))
                .filter(|(_, user)| native.dfg.inst_values(*user).any(|arg| native.dfg.resolve_aliases(arg) == value))
                .map(|(block, _)| block).collect();
            (!uses.is_empty()).then_some((block, uses))
        }).collect()
}

/// Checks that the two loop versions keep one shared literal, dominating both and used inside each.
fn assert_shared_constant_structure(
    compiler: &mut cranelift_codegen::Context,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) {
    cranelift_codegen::verify_function(&compiler.func, isa).unwrap();
    compiler.flowgraph();
    compiler.compute_loop_analysis();
    let native = &compiler.func;
    assert_eq!(
        compiler.loop_analysis.loops().count(),
        2,
        "distinct recurrences retain both versions: {native}"
    );
    let live_literals = shared_literal_uses(native);
    assert_eq!(
        live_literals.len(),
        1,
        "one literal serves both loop versions: {native}"
    );
    let (parent, uses) = &live_literals[0];
    assert!(compiler.loop_analysis.innermost_loop(*parent).is_none());
    for lp in compiler.loop_analysis.loops() {
        let header = compiler.loop_analysis.loop_header(lp);
        assert_eq!(compiler.domtree.idom(header), Some(*parent));
        assert!(
            uses.iter()
                .any(|block| compiler.loop_analysis.is_in_loop(*block, lp)),
            "shared constant reaches {lp}"
        );
    }
}

/// Runs the shared-constant loops over seeds, trip counts, arms and stop flags, checking results and the observed word.
fn assert_shared_constant_results(
    run: unsafe extern "C" fn(u64, i64, u64, *const std::sync::atomic::AtomicU8, *mut u64) -> u64,
    ty: ir::Type,
) {
    use std::sync::atomic::AtomicU8;
    const UNTOUCHED: u64 = 0x55;
    let mask = u64::MAX >> (u64::BITS - ty.bits());
    for seed in [0_u64, 1, i32::MAX as u64, i64::MAX as u64, u64::MAX] {
        for trips in [-1_i64, 0, 1, 2, 17, 257] {
            for arm in [0, 1] {
                for requested in [0, 1] {
                    let flag = AtomicU8::new(requested);
                    let mut observed = UNTOUCHED;
                    let actual_trips = if requested == 0 { trips.max(0) } else { 0 };
                    let expected = (0..actual_trips).fold(seed & mask, |value, _| {
                        (if arm != 0 {
                            value ^ FEEDBACK
                        } else {
                            value.wrapping_add(FEEDBACK)
                        }) & mask
                    });
                    assert_eq!(
                        unsafe { run(seed, trips, arm, &flag, &mut observed) },
                        expected,
                        "{ty}, seed={seed}, trips={trips}, arm={arm}, stop={requested}"
                    );
                    assert_eq!(
                        observed,
                        if actual_trips == 0 {
                            UNTOUCHED
                        } else {
                            expected
                        }
                    );
                }
            }
        }
    }
}
