//! Compiled-tier regressions: loop carried.

use super::*;
use std::sync::atomic::AtomicU8;
const FEEDBACK: u64 = 0xD008;
const STORED_MASK: u64 = 0x55;
const UPDATE_LABEL: u32 = 0;
const STORE_SOURCE_OFFSET: u32 = 42;

fn narrow_to(builder: &mut FunctionBuilder<'_>, ty: ir::Type, value: ir::Value) -> ir::Value {
    if ty == types::I32 {
        builder.ins().ireduce(ty, value)
    } else {
        value
    }
}


/// Narrows the start and bound parameters to `ty`, labels the bound, and leaves the countdown
/// to the exit at once when the start already equals the bound, else enters the header with the
/// start. Returns the narrowed bound.
fn emit_countdown_entry_test(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    args: &[ir::Value],
    bound_label: ir::ValueLabel,
    exit: ir::Block,
    header: ir::Block,
) -> ir::Value {
    let start = narrow_to(builder, ty, args[0]);
    let bound = narrow_to(builder, ty, args[1]);
    builder.set_srcloc(ir::SourceLoc::new(0));
    builder.set_val_label(bound, bound_label);
    let empty = builder.ins().icmp(IntCC::Equal, start, bound);
    builder
        .ins()
        .brif(empty, exit, &[start.into()], header, &[start.into()]);
    bound
}

/// Switches to the exit block and returns its one parameter, widened to a word, as the function's result.
fn emit_countdown_exit(builder: &mut FunctionBuilder<'_>, ty: ir::Type, exit: ir::Block) {
    builder.switch_to_block(exit);
    let result = builder.block_params(exit)[0];
    let result = widen_to_word(builder, ty, result);
    builder.ins().return_(&[result]);
}

/// Leaves to the exit with the next counter value when the stop flag is set, else goes on to the
/// comparison block.
fn emit_stop_check(
    builder: &mut FunctionBuilder<'_>,
    flag: ir::Value,
    next: ir::Value,
    exit: ir::Block,
    comparison: ir::Block,
) {
    let stop = builder
        .ins()
        .atomic_load(types::I8, MemFlagsData::trusted(), flag);
    builder
        .ins()
        .brif(stop, exit, &[next.into()], comparison, &[]);
}

/// Leaves to the exit when the counter reached the bound, else goes on to the backedge.
fn emit_bound_check(
    builder: &mut FunctionBuilder<'_>,
    next: ir::Value,
    bound: ir::Value,
    exit: ir::Block,
    backedge: ir::Block,
) {
    let done = builder.ins().icmp(IntCC::Equal, next, bound);
    builder
        .ins()
        .brif(done, exit, &[next.into()], backedge, &[]);
}


/// Creates the countdown's blocks in order (entry, header, comparison, backedge, exit), with the
/// header and exit taking one `ty` parameter each.
fn countdown_blocks(builder: &mut FunctionBuilder<'_>, ty: ir::Type) -> [ir::Block; 5] {
    let entry = builder.create_block();
    let header = builder.create_block();
    let comparison = builder.create_block();
    let backedge = builder.create_block();
    let exit = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(header, ty);
    builder.append_block_param(exit, ty);
    [entry, header, comparison, backedge, exit]
}

/// The countdown's backedge: stores the bound to the observed address at the probe's location, then
/// jumps back to the header with the next counter value.
fn emit_countdown_backedge(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    bound: ir::Value,
    next: ir::Value,
    observed_address: ir::Value,
    backedge: ir::Block,
    header: ir::Block,
    probe_location: ir::SourceLoc,
) {
    builder.switch_to_block(backedge);
    builder.set_srcloc(probe_location);
    let observed = widen_to_word(builder, ty, bound);
    builder
        .ins()
        .store(MemFlagsData::trusted(), observed, observed_address, 0);
    builder.set_srcloc(ir::SourceLoc::new(0));
    builder.ins().jump(header, &[next.into()]);
}

/// The value of a `ty` word widened to the 64-bit result width; I64 words pass through unchanged.
fn widen_to_word(builder: &mut FunctionBuilder<'_>, ty: ir::Type, value: ir::Value) -> ir::Value {
    if ty == types::I32 {
        builder.ins().uextend(types::I64, value)
    } else {
        value
    }
}

/// The countdown's result: the seed without trips, else the seed stepped once when the stop flag was
/// set, else the bound.
fn expected_countdown_result(
    seed: u64,
    bound: u64,
    step: i64,
    trips: u64,
    requested: u8,
    mask: u64,
) -> u64 {
    if trips == 0 {
        seed
    } else if requested != 0 {
        seed.wrapping_add(step as u64) & mask
    } else {
        bound
    }
}

fn assert_countdown_results(memory: &CodeMemory, ty: ir::Type, step: i64) {
    // SAFETY: the verified function has four word inputs and one word
    // output; the pointers name a live atomic byte and writable probe.
    let run = unsafe {
        std::mem::transmute::<
            *mut u8,
            unsafe extern "C" fn(u64, u64, *const AtomicU8, *mut u64) -> u64,
        >(memory.pointer())
    };
    let mask = u64::MAX >> (u64::BITS - ty.bits());
    for seed in [0_u64, 1, u64::MAX, i32::MAX as u64, i64::MAX as u64] {
        for trips in [0_u64, 1, 2, 17, 257] {
            for requested in [0_u8, 1] {
                let seed = seed & mask;
                let bound = seed.wrapping_add(trips.wrapping_mul(step as u64)) & mask;
                let flag = AtomicU8::new(requested);
                let expected = expected_countdown_result(seed, bound, step, trips, requested, mask);
                let mut probe = 0;
                assert_eq!(
                    unsafe { run(seed, bound, &flag, &mut probe) },
                    expected,
                    "{ty} step{step} seed{seed} trips{trips} stop{requested}"
                );
                assert_eq!(
                    probe,
                    if trips > 1 && requested == 0 {
                        bound
                    } else {
                        0
                    }
                );
            }
        }
    }
}

/// Checks the countdown's compiled layout: the bound's debug range, the relocated probe inside it, and
/// the increasing block starts.
fn assert_countdown_layout(
    compiled: &cranelift_codegen::CompiledCode,
    bound_label: ir::ValueLabel,
    probe_location: ir::SourceLoc,
) {
    let locations = compiled
        .value_labels_ranges
        .get(&bound_label)
        .expect("live bound label");
    assert!(!locations.is_empty());
    assert!(
        locations
            .windows(2)
            .all(|pair| pair[0].end <= pair[1].start)
    );
    assert_probes_inside_bound_range(compiled, bound_label, probe_location);
    assert!(compiled.bb_starts.windows(2).all(|pair| pair[0] < pair[1]));
    #[cfg(target_arch = "aarch64")]
    assert_aarch64_cfg_edges(compiled);
}

/// Checks that the countdown's relocated probe stores keep a debug range of the bound: each probe is
/// covered by a range of the bound label.
fn assert_probes_inside_bound_range(
    compiled: &cranelift_codegen::CompiledCode,
    bound_label: ir::ValueLabel,
    probe_location: ir::SourceLoc,
) {
    let locations = compiled
        .value_labels_ranges
        .get(&bound_label)
        .expect("live bound label");
    let probes: Vec<_> = compiled
        .buffer
        .get_srclocs_sorted()
        .iter()
        .filter(|source| {
            source.loc == ir::MaybeRelSourceLoc::abs(probe_location) && source.start < source.end
        })
        .collect();
    assert!(
        !probes.is_empty(),
        "the relocated backedge must retain its probe"
    );
    for probe in probes {
        assert!(
            locations
                .iter()
                .any(|range| range.start <= probe.start && probe.end <= range.end),
            "bound debug location must cover its relocated use: {}..{}, {locations:?}",
            probe.start,
            probe.end
        );
    }
}

/// Checks that the countdown's loop has one loop and that a single update serves both the comparison
/// and the backedge.
fn assert_single_update_in_loop(native: &ir::Function, ty: ir::Type, step: i64) {
    let cfg = cranelift_codegen::flowgraph::ControlFlowGraph::with_function(native);
    let dom = cranelift_codegen::dominator_tree::DominatorTree::with_function(native, &cfg);
    let mut loops = cranelift_codegen::loop_analysis::LoopAnalysis::new();
    loops.compute(native, &cfg, &dom);
    assert_eq!(loops.loops().count(), 1);
    let updates = native
        .layout
        .blocks()
        .filter(|block| loops.innermost_loop(*block).is_some())
        .flat_map(|block| native.layout.block_insts(block))
        .filter(|inst| native.dfg.insts[*inst].opcode() == ir::Opcode::Iadd)
        .count();
    assert_eq!(
        updates, 1,
        "one update serves comparison and backedge: {ty} step{step}\n{native}"
    );
}


#[path = "loop_carried/shared_update.rs"]
mod shared_update;

#[path = "loop_carried/shared_constant.rs"]
mod shared_constant;
