//! Compiled-tier regressions: loop carried.

use super::*;
const FEEDBACK: u64 = 0xD008;
const STORED_MASK: u64 = 0x55;
const UPDATE_LABEL: u32 = 0;
const STORE_SOURCE_OFFSET: u32 = 42;


fn narrow_to(builder: &mut FunctionBuilder<'_>, ty: ir::Type, value: ir::Value) -> ir::Value {
    if ty == types::I32 { builder.ins().ireduce(ty, value) } else { value }
}

fn countdown_function(isa: &dyn cranelift_codegen::isa::TargetIsa, ty: ir::Type, step: i64, bound_label: ir::ValueLabel, probe_location: ir::SourceLoc) -> ir::Function {
    const TEST_NAMESPACE: u32 = u32::from_be_bytes(*b"QLCU");
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 4]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut function = ir::Function::with_name_signature(UserFuncName::user(TEST_NAMESPACE, 0), signature);
    function.collect_debug_info();
    let mut context = FunctionBuilderContext::new(); let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block(); let header = builder.create_block();
    let comparison = builder.create_block(); let backedge = builder.create_block();
    let exit = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(header, ty); builder.append_block_param(exit, ty);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let start = narrow_to(&mut builder, ty, args[0]);
    let bound = narrow_to(&mut builder, ty, args[1]);
    builder.set_srcloc(ir::SourceLoc::new(0)); builder.set_val_label(bound, bound_label);
    let empty = builder.ins().icmp(IntCC::Equal, start, bound);
    builder.ins().brif(empty, exit, &[start.into()], header, &[start.into()]);
    builder.switch_to_block(header);
    let previous = builder.block_params(header)[0]; let next = builder.ins().iadd_imm_u(previous, step);
    let stop = builder.ins().atomic_load(types::I8, MemFlagsData::trusted(), args[2]);
    builder.ins().brif(stop, exit, &[next.into()], comparison, &[]);
    builder.switch_to_block(comparison);
    let done = builder.ins().icmp(IntCC::Equal, next, bound);
    builder.ins().brif(done, exit, &[next.into()], backedge, &[]);
    builder.switch_to_block(backedge);
    builder.set_srcloc(probe_location);
    let observed = if ty == types::I32 { builder.ins().uextend(types::I64, bound) } else { bound };
    builder.ins().store(MemFlagsData::trusted(), observed, args[3], 0);
    builder.set_srcloc(ir::SourceLoc::new(0)); builder.ins().jump(header, &[next.into()]);
    builder.switch_to_block(exit);
    let result = builder.block_params(exit)[0]; let result = if ty == types::I32 { builder.ins().uextend(types::I64, result) } else { result };
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());

    function
}

fn assert_countdown_results(memory: &CodeMemory, ty: ir::Type, step: i64) {
    // SAFETY: the verified function has four word inputs and one word
    // output; the pointers name a live atomic byte and writable probe.
    let run = unsafe { std::mem::transmute::<*mut u8,
        unsafe extern "C" fn(u64, u64, *const AtomicU8, *mut u64) -> u64>(memory.pointer()) };
    let mask = u64::MAX >> (u64::BITS - ty.bits());
    for seed in [0_u64, 1, u64::MAX, i32::MAX as u64, i64::MAX as u64] {
        for trips in [0_u64, 1, 2, 17, 257] { for requested in [0_u8, 1] {
            let seed = seed & mask;
            let bound = seed.wrapping_add(trips.wrapping_mul(step as u64)) & mask;
            let flag = AtomicU8::new(requested);
            let expected = if trips == 0 { seed } else if requested != 0 {
                seed.wrapping_add(step as u64) & mask
            } else { bound };
            let mut probe = 0;
            assert_eq!(unsafe { run(seed, bound, &flag, &mut probe) }, expected,
                "{ty} step{step} seed{seed} trips{trips} stop{requested}");
            assert_eq!(probe, if trips > 1 && requested == 0 { bound } else { 0 });
        }}
    }
}

#[test]
fn loop_carried_updates_reuse_the_comparison_value() {
    use std::sync::atomic::AtomicU8;
    use cranelift_codegen::settings::Configurable;
    const TEST_NAMESPACE: u32 = u32::from_be_bytes(*b"QLCU");
    const BOUND_LABEL_INDEX: u32 = 0;
    let bound_label = ir::ValueLabel::from_u32(BOUND_LABEL_INDEX);
    const PROBE_SOURCE_OFFSET: u32 = 42;
    let probe_location = ir::SourceLoc::new(PROBE_SOURCE_OFFSET);
    let mut flags = cranelift_codegen::settings::builder();
    flags.set("opt_level", "speed").unwrap();
    flags.set("machine_code_cfg_info", "true").unwrap();
    let isa = cranelift_native::builder().unwrap().finish(cranelift_codegen::settings::Flags::new(flags)).unwrap();
    for ty in [types::I32, types::I64] { for step in [1_i64, -1, 7, -7] {
        let function = countdown_function(&*isa, ty, step, bound_label, probe_location);
        let mut compiler = cranelift_codegen::Context::for_function(function); compiler.set_disasm(true);
        let compiled = compiler.compile(&*isa, &mut cranelift_codegen::control::ControlPlane::default()).unwrap();
        let locations = compiled.value_labels_ranges.get(&bound_label).expect("live bound label");
        assert!(!locations.is_empty());
        assert!(locations.windows(2).all(|pair| pair[0].end <= pair[1].start));
        let probes: Vec<_> = compiled.buffer.get_srclocs_sorted().iter()
            .filter(|source| source.loc == ir::MaybeRelSourceLoc::abs(probe_location) && source.start < source.end).collect();
        assert!(!probes.is_empty(), "the relocated backedge must retain its probe");
        for probe in probes {
            assert!(locations.iter().any(|range| range.start <= probe.start && probe.end <= range.end),
                "bound debug location must cover its relocated use: {}..{}, {locations:?}", probe.start, probe.end);
        }
        assert!(compiled.bb_starts.windows(2).all(|pair| pair[0] < pair[1]));
        #[cfg(target_arch = "aarch64")]
        assert_aarch64_cfg_edges(compiled);
        let memory = CodeMemory::new(compiled.buffer.data()).unwrap(); let native = &compiler.func;
        let cfg = cranelift_codegen::flowgraph::ControlFlowGraph::with_function(native); let dom = cranelift_codegen::dominator_tree::DominatorTree::with_function(native, &cfg);
        let mut loops = cranelift_codegen::loop_analysis::LoopAnalysis::new(); loops.compute(native, &cfg, &dom);
        assert_eq!(loops.loops().count(), 1);
        let updates = native.layout.blocks().filter(|block| loops.innermost_loop(*block).is_some()).flat_map(|block| native.layout.block_insts(block))
            .filter(|inst| native.dfg.insts[*inst].opcode() == ir::Opcode::Iadd).count();
        assert_eq!(updates, 1, "one update serves comparison and backedge: {ty} step{step}\n{native}");
        assert_countdown_results(&memory, ty, step);
    }}
}

/// The blocks of the shared-update loop, created in the order the loop lays them out.
struct SharedUpdateBlocks {
    header: ir::Block,
    body: ir::Block,
    odd: ir::Block,
    even: ir::Block,
    join: ir::Block,
    left: ir::Block,
    right: ir::Block,
    latch: ir::Block,
    exit: ir::Block,
}

/// Builds a loop whose two store arms and next iteration all read one shared producer.
fn shared_update_function(isa: &dyn cranelift_codegen::isa::TargetIsa, ty: ir::Type) -> ir::Function {
    const TEST_NAMESPACE: u32 = u32::from_be_bytes(*b"QLSP");
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 5]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut function = ir::Function::with_name_signature(UserFuncName::user(TEST_NAMESPACE, 0), signature);
    function.collect_debug_info();
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    let blocks = SharedUpdateBlocks {
        header: builder.create_block(),
        body: builder.create_block(),
        odd: builder.create_block(),
        even: builder.create_block(),
        join: builder.create_block(),
        left: builder.create_block(),
        right: builder.create_block(),
        latch: builder.create_block(),
        exit: builder.create_block(),
    };
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(blocks.header, ty);
    builder.append_block_param(blocks.header, types::I64);
    builder.append_block_param(blocks.join, ty);
    builder.append_block_param(blocks.join, ty);
    builder.append_block_param(blocks.exit, ty);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let seed = if ty == types::I32 { builder.ins().ireduce(ty, args[0]) } else { args[0] };
    builder.ins().brif(args[1], blocks.header, &[seed.into(), args[1].into()], blocks.exit, &[seed.into()]);
    shared_update_loop(&mut builder, ty, &args, &blocks);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

/// Emits the loop's header, shared producer, store arms and latch, leaving the exit block returning the word.
fn shared_update_loop(builder: &mut FunctionBuilder<'_>, ty: ir::Type, args: &[ir::Value], blocks: &SharedUpdateBlocks) {
    builder.switch_to_block(blocks.header);
    let previous = builder.block_params(blocks.header)[0];
    let count = builder.block_params(blocks.header)[1];
    let stop = builder.ins().atomic_load(types::I8, MemFlagsData::trusted(), args[4]);
    builder.ins().brif(stop, blocks.exit, &[previous.into()], blocks.body, &[]);
    builder.switch_to_block(blocks.body);
    let shifted = builder.ins().ushr_imm_u(previous, 1);
    let low = builder.ins().band_imm_u(previous, 1);
    builder.ins().brif(low, blocks.odd, &[], blocks.even, &[]);
    builder.switch_to_block(blocks.odd);
    let feedback = builder.ins().iconst(ty, FEEDBACK as i64);
    builder.ins().jump(blocks.join, &[shifted.into(), feedback.into()]);
    builder.switch_to_block(blocks.even);
    let zero = builder.ins().iconst(ty, 0);
    builder.ins().jump(blocks.join, &[shifted.into(), zero.into()]);
    builder.switch_to_block(blocks.join);
    let operands = [builder.block_params(blocks.join)[0], builder.block_params(blocks.join)[1]];
    let next = builder.ins().bxor(operands[0], operands[1]);
    builder.set_val_label(next, ir::ValueLabel::from_u32(UPDATE_LABEL));
    let wide = if ty == types::I32 { builder.ins().uextend(types::I64, next) } else { next };
    builder.ins().brif(args[2], blocks.left, &[], blocks.right, &[]);
    builder.switch_to_block(blocks.left);
    builder.set_srcloc(ir::SourceLoc::new(STORE_SOURCE_OFFSET));
    builder.ins().store(MemFlagsData::trusted(), wide, args[3], 0);
    builder.ins().jump(blocks.latch, &[]);
    builder.switch_to_block(blocks.right);
    let encoded = builder.ins().bxor_imm_u(wide, STORED_MASK as i64);
    builder.ins().store(MemFlagsData::trusted(), encoded, args[3], core::mem::size_of::<u64>() as i32);
    builder.ins().jump(blocks.latch, &[]);
    builder.switch_to_block(blocks.latch);
    builder.set_srcloc(ir::SourceLoc::new(0));
    let remaining = builder.ins().iadd_imm_s(count, -1);
    builder.ins().brif(remaining, blocks.header, &[next.into(), remaining.into()], blocks.exit, &[next.into()]);
    builder.switch_to_block(blocks.exit);
    let result = builder.block_params(blocks.exit)[0];
    let result = if ty == types::I32 { builder.ins().uextend(types::I64, result) } else { result };
    builder.ins().return_(&[result]);
}

/// Checks that the shared update label covers the relocated store probes on both storage arms.
fn assert_update_label_covers_stores(compiled: &cranelift_codegen::CompiledCode) {
    let update_label = ir::ValueLabel::from_u32(UPDATE_LABEL);
    let store_location = ir::SourceLoc::new(STORE_SOURCE_OFFSET);
    let locations = compiled.value_labels_ranges.get(&update_label).expect("live update label");
    let probes: Vec<_> = compiled.buffer.get_srclocs_sorted().iter()
        .filter(|source| source.loc == ir::MaybeRelSourceLoc::abs(store_location) && source.start < source.end).collect();
    assert!(!probes.is_empty());
    assert!(probes.iter().all(|probe| locations.iter().any(|range|
        range.start <= probe.start && probe.end <= range.end)), "update label covers both storage arms");
}

/// Checks that the shared producer, one shift, serves both stores and the next iteration.
fn assert_one_shared_producer(native: &ir::Function, ty: ir::Type) {
    let shifts = native.layout.blocks().flat_map(|block| native.layout.block_insts(block))
        .filter(|inst| native.dfg.insts[*inst].opcode() == ir::Opcode::Ushr).count();
    assert_eq!(shifts, 1, "one producer serves both stores and the next iteration: {ty}\n{native}");
}

/// Runs the shared-update loop over seeds, trip counts, arms and stop flags, checking results and cells.
fn assert_shared_update_results(run: unsafe extern "C" fn(u64, u64, u64, *mut u64, *const std::sync::atomic::AtomicU8) -> u64, ty: ir::Type) {
    use std::sync::atomic::AtomicU8;
    let mask = u64::MAX >> (u64::BITS - ty.bits());
    for seed in [0, 1, 123456789, u64::MAX, i64::MIN as u64] {
        for trips in [0, 1, 2, 17, 257] { for arm in [0, 1] { for requested in [0, 1] {
            let seed = seed & mask;
            let flag = AtomicU8::new(requested);
            let mut cells = [0_u64; 2];
            let expected = (0..if requested == 0 { trips } else { 0 }).fold(seed, |value, _|
                (value >> 1) ^ if value & 1 != 0 { FEEDBACK } else { 0 });
            assert_eq!(unsafe { run(seed, trips, arm, cells.as_mut_ptr(), &flag) }, expected);
            let expected_cells = if requested != 0 || trips == 0 { [0, 0] }
                else if arm != 0 { [expected, 0] } else { [0, expected ^ STORED_MASK] };
            assert_eq!(cells, expected_cells, "{ty} seed{seed} trips{trips} arm{arm} stop{requested}");
        }}}
    }
}

#[test]
fn loop_carried_updates_share_branch_store_and_backedge_placement() {
    use std::sync::atomic::AtomicU8;
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I32, types::I64] {
        let function = shared_update_function(&*isa, ty);
        let mut compiler = cranelift_codegen::Context::for_function(function);
        let compiled = compiler.compile(&*isa, &mut cranelift_codegen::control::ControlPlane::default()).unwrap();
        assert_update_label_covers_stores(compiled);
        let memory = CodeMemory::new(compiled.buffer.data()).unwrap();
        assert_one_shared_producer(&compiler.func, ty);
        // SAFETY: the verified ABI takes three words and live pointers to
        // two writable words and an atomic stop byte, returning a word.
        let run = unsafe { std::mem::transmute::<*mut u8,
            unsafe extern "C" fn(u64, u64, u64, *mut u64, *const AtomicU8) -> u64>(memory.pointer()) };
        assert_shared_update_results(run, ty);
    }
}

/// Builds two loops that share one feedback literal, entered on alternate arms with exact exits.
fn shared_constant_function(isa: &dyn cranelift_codegen::isa::TargetIsa, ty: ir::Type) -> ir::Function {
    const TEST_NAMESPACE: u32 = u32::from_be_bytes(*b"QLCP");
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 5]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut function = ir::Function::with_name_signature(UserFuncName::user(TEST_NAMESPACE, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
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
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let seed = if ty == types::I32 { builder.ins().ireduce(ty, args[0]) } else { args[0] };
    let empty = builder.ins().icmp_imm_s(IntCC::SignedLessThanOrEqual, args[1], 0);
    builder.ins().brif(empty, exit, &[seed.into()], choose, &[]);
    builder.switch_to_block(choose);
    builder.ins().brif(args[2], headers[0], &[seed.into(), args[1].into()], headers[1], &[seed.into(), args[1].into()]);
    for arm in 0..headers.len() {
        shared_constant_arm(&mut builder, ty, &args, arm, headers[arm], bodies[arm], exit);
    }
    builder.switch_to_block(exit);
    let result = builder.block_params(exit)[0];
    let result = if ty == types::I32 { builder.ins().uextend(types::I64, result) } else { result };
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

/// Emits one shared-constant loop: a header that exits early on the stop flag, and a body that stores the updated word.
fn shared_constant_arm(
    builder: &mut FunctionBuilder<'_>, ty: ir::Type, args: &[ir::Value], arm: usize,
    header: ir::Block, body: ir::Block, exit: ir::Block,
) {
    builder.switch_to_block(header);
    let previous = builder.block_params(header)[0];
    let count = builder.block_params(header)[1];
    let stop = builder.ins().atomic_load(types::I8, MemFlagsData::trusted(), args[3]);
    builder.ins().brif(stop, exit, &[previous.into()], body, &[]);
    builder.switch_to_block(body);
    let feedback = builder.ins().iconst(ty, FEEDBACK as i64);
    let next = if arm == 0 { builder.ins().bxor(previous, feedback) }
        else { builder.ins().iadd(previous, feedback) };
    let observed = if ty == types::I32 { builder.ins().uextend(types::I64, next) } else { next };
    builder.ins().store(MemFlagsData::trusted(), observed, args[4], 0);
    let remaining = builder.ins().iadd_imm_s(count, -1);
    builder.ins().brif(remaining, header, &[next.into(), remaining.into()], exit, &[next.into()]);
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
fn assert_shared_constant_structure(compiler: &mut cranelift_codegen::Context, isa: &dyn cranelift_codegen::isa::TargetIsa) {
    cranelift_codegen::verify_function(&compiler.func, isa).unwrap();
    compiler.flowgraph();
    compiler.compute_loop_analysis();
    let native = &compiler.func;
    assert_eq!(compiler.loop_analysis.loops().count(), 2, "distinct recurrences retain both versions: {native}");
    let live_literals = shared_literal_uses(native);
    assert_eq!(live_literals.len(), 1, "one literal serves both loop versions: {native}");
    let (parent, uses) = &live_literals[0];
    assert!(compiler.loop_analysis.innermost_loop(*parent).is_none());
    for lp in compiler.loop_analysis.loops() {
        let header = compiler.loop_analysis.loop_header(lp);
        assert_eq!(compiler.domtree.idom(header), Some(*parent));
        assert!(uses.iter().any(|block| compiler.loop_analysis.is_in_loop(*block, lp)), "shared constant reaches {lp}");
    }
}

/// Runs the shared-constant loops over seeds, trip counts, arms and stop flags, checking results and the observed word.
fn assert_shared_constant_results(run: unsafe extern "C" fn(u64, i64, u64, *const std::sync::atomic::AtomicU8, *mut u64) -> u64, ty: ir::Type) {
    use std::sync::atomic::AtomicU8;
    const UNTOUCHED: u64 = 0x55;
    let mask = u64::MAX >> (u64::BITS - ty.bits());
    for seed in [0_u64, 1, i32::MAX as u64, i64::MAX as u64, u64::MAX] {
        for trips in [-1_i64, 0, 1, 2, 17, 257] { for arm in [0, 1] { for requested in [0, 1] {
            let flag = AtomicU8::new(requested);
            let mut observed = UNTOUCHED;
            let actual_trips = if requested == 0 { trips.max(0) } else { 0 };
            let expected = (0..actual_trips).fold(seed & mask, |value, _|
                (if arm != 0 { value ^ FEEDBACK } else { value.wrapping_add(FEEDBACK) }) & mask);
            assert_eq!(unsafe { run(seed, trips, arm, &flag, &mut observed) }, expected,
                "{ty}, seed={seed}, trips={trips}, arm={arm}, stop={requested}");
            assert_eq!(observed, if actual_trips == 0 { UNTOUCHED } else { expected });
        } } }
    }
}

#[test]
fn loop_constants_share_conditional_entries_and_preserve_exact_exits() {
    use std::sync::atomic::AtomicU8;
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I32, types::I64] {
        let function = shared_constant_function(&*isa, ty);
        let mut compiler = cranelift_codegen::Context::for_function(function);
        let compiled = compiler.compile(&*isa, &mut cranelift_codegen::control::ControlPlane::default()).unwrap();
        let memory = CodeMemory::new(compiled.buffer.data()).unwrap();
        assert_shared_constant_structure(&mut compiler, &*isa);
        // SAFETY: the verified ABI receives three scalar words and live
        // pointers to an atomic byte and writable word; it returns one word.
        let run = unsafe { std::mem::transmute::<*mut u8,
            unsafe extern "C" fn(u64, i64, u64, *const AtomicU8, *mut u64) -> u64>(memory.pointer()) };
        assert_shared_constant_results(run, ty);
    }
}
