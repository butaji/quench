use super::*;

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
// HAND-WRITTEN [emits machine code by hand]
// Why: builds the Cranelift function for the shared-update test by hand, choosing its blocks and instructions itself.
// Delete by: the update row's Emit projection through the emit driver (compiled/emit_machine) should produce this function.
fn shared_update_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
) -> ir::Function {
    let mut function = new_shared_update_function(isa);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    let blocks = create_shared_update_blocks(&mut builder);
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(blocks.header, ty);
    builder.append_block_param(blocks.header, types::I64);
    builder.append_block_param(blocks.join, ty);
    builder.append_block_param(blocks.join, ty);
    builder.append_block_param(blocks.exit, ty);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let seed = narrow_to(&mut builder, ty, args[0]);
    builder.ins().brif(
        args[1],
        blocks.header,
        &[seed.into(), args[1].into()],
        blocks.exit,
        &[seed.into()],
    );
    shared_update_loop(&mut builder, ty, &args, &blocks);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

/// The shared-update function over its five 64-bit parameters, with debug info collected.
fn new_shared_update_function(isa: &dyn cranelift_codegen::isa::TargetIsa) -> ir::Function {
    const TEST_NAMESPACE: u32 = u32::from_be_bytes(*b"QLSP");
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 5]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut function =
        ir::Function::with_name_signature(UserFuncName::user(TEST_NAMESPACE, 0), signature);
    function.collect_debug_info();
    function
}

/// Creates the shared-update loop's blocks, in the order the loop lays them out.
fn create_shared_update_blocks(builder: &mut FunctionBuilder<'_>) -> SharedUpdateBlocks {
    SharedUpdateBlocks {
        header: builder.create_block(),
        body: builder.create_block(),
        odd: builder.create_block(),
        even: builder.create_block(),
        join: builder.create_block(),
        left: builder.create_block(),
        right: builder.create_block(),
        latch: builder.create_block(),
        exit: builder.create_block(),
    }
}

/// Emits the loop's header, shared producer, store arms and latch, leaving the exit block returning the word.
// HAND-WRITTEN [emits machine code by hand]
// Why: hand-emits the loop header and its branch instructions for the shared update.
// Delete by: a loop row's Emit projection through the emit driver (compiled/emit_machine) should emit the header.
fn shared_update_loop(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    args: &[ir::Value],
    blocks: &SharedUpdateBlocks,
) {
    builder.switch_to_block(blocks.header);
    let previous = builder.block_params(blocks.header)[0];
    let count = builder.block_params(blocks.header)[1];
    let stop = builder
        .ins()
        .atomic_load(types::I8, MemFlagsData::trusted(), args[4]);
    builder
        .ins()
        .brif(stop, blocks.exit, &[previous.into()], blocks.body, &[]);
    builder.switch_to_block(blocks.body);
    let shifted = builder.ins().ushr_imm_u(previous, 1);
    let low = builder.ins().band_imm_u(previous, 1);
    builder.ins().brif(low, blocks.odd, &[], blocks.even, &[]);
    emit_feedback_arms(builder, ty, blocks, shifted);
    builder.switch_to_block(blocks.join);
    let operands = [
        builder.block_params(blocks.join)[0],
        builder.block_params(blocks.join)[1],
    ];
    let next = builder.ins().bxor(operands[0], operands[1]);
    builder.set_val_label(next, ir::ValueLabel::from_u32(UPDATE_LABEL));
    let wide = widen_to_word(builder, ty, next);
    builder
        .ins()
        .brif(args[2], blocks.left, &[], blocks.right, &[]);
    emit_store_arms(builder, blocks, args[3], wide);
    emit_latch(builder, blocks, count, next);
    builder.switch_to_block(blocks.exit);
    let result = builder.block_params(blocks.exit)[0];
    let result = widen_to_word(builder, ty, result);
    builder.ins().return_(&[result]);
}

/// Emits the two feedback arms, each jumping to the join with the shifted word and its feedback.
// HAND-WRITTEN [emits machine code by hand]
// Why: hand-emits the odd and even feedback arms that pick between two update results.
// Delete by: a tier-free Emit projection of the update row, driven by compiled/emit_machine, should own these arms.
fn emit_feedback_arms(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    blocks: &SharedUpdateBlocks,
    shifted: ir::Value,
) {
    builder.switch_to_block(blocks.odd);
    let feedback = builder.ins().iconst(ty, FEEDBACK as i64);
    builder
        .ins()
        .jump(blocks.join, &[shifted.into(), feedback.into()]);
    builder.switch_to_block(blocks.even);
    let zero = builder.ins().iconst(ty, 0);
    builder
        .ins()
        .jump(blocks.join, &[shifted.into(), zero.into()]);
}

/// Emits the two store arms: the word is stored at `address`, or stored xored with the stored mask
/// in the next word; both arms then jump to the latch.
// HAND-WRITTEN [emits machine code by hand]
// Why: hand-emits the store arms that write the wide value at the given address.
// Delete by: the staged store row's Emit projection through compiled/emit_machine should emit these arms.
fn emit_store_arms(
    builder: &mut FunctionBuilder<'_>,
    blocks: &SharedUpdateBlocks,
    address: ir::Value,
    wide: ir::Value,
) {
    builder.switch_to_block(blocks.left);
    builder.set_srcloc(ir::SourceLoc::new(STORE_SOURCE_OFFSET));
    builder
        .ins()
        .store(MemFlagsData::trusted(), wide, address, 0);
    builder.ins().jump(blocks.latch, &[]);
    builder.switch_to_block(blocks.right);
    let encoded = builder.ins().bxor_imm_u(wide, STORED_MASK as i64);
    builder.ins().store(
        MemFlagsData::trusted(),
        encoded,
        address,
        core::mem::size_of::<u64>() as i32,
    );
    builder.ins().jump(blocks.latch, &[]);
}

/// Emits the latch: counts one trip down, continuing to the header with the next word while trips
/// remain and otherwise leaving to the exit with it.
// HAND-WRITTEN [emits machine code by hand]
// Why: hand-emits the latch block that bumps the count and carries the next value.
// Delete by: the loop row's Emit projection through compiled/emit_machine should emit the latch.
fn emit_latch(
    builder: &mut FunctionBuilder<'_>,
    blocks: &SharedUpdateBlocks,
    count: ir::Value,
    next: ir::Value,
) {
    builder.switch_to_block(blocks.latch);
    builder.set_srcloc(ir::SourceLoc::new(0));
    let remaining = builder.ins().iadd_imm_s(count, -1);
    builder.ins().brif(
        remaining,
        blocks.header,
        &[next.into(), remaining.into()],
        blocks.exit,
        &[next.into()],
    );
}

/// Checks that the shared update label covers the relocated store probes on both storage arms.
fn assert_update_label_covers_stores(compiled: &cranelift_codegen::CompiledCode) {
    let update_label = ir::ValueLabel::from_u32(UPDATE_LABEL);
    let store_location = ir::SourceLoc::new(STORE_SOURCE_OFFSET);
    let locations = compiled
        .value_labels_ranges
        .get(&update_label)
        .expect("live update label");
    let probes: Vec<_> = compiled
        .buffer
        .get_srclocs_sorted()
        .iter()
        .filter(|source| {
            source.loc == ir::MaybeRelSourceLoc::abs(store_location) && source.start < source.end
        })
        .collect();
    assert!(!probes.is_empty());
    assert!(
        probes.iter().all(|probe| locations
            .iter()
            .any(|range| range.start <= probe.start && probe.end <= range.end)),
        "update label covers both storage arms"
    );
}

/// Checks that the shared producer, one shift, serves both stores and the next iteration.
fn assert_one_shared_producer(native: &ir::Function, ty: ir::Type) {
    let shifts = native
        .layout
        .blocks()
        .flat_map(|block| native.layout.block_insts(block))
        .filter(|inst| native.dfg.insts[*inst].opcode() == ir::Opcode::Ushr)
        .count();
    assert_eq!(
        shifts, 1,
        "one producer serves both stores and the next iteration: {ty}\n{native}"
    );
}

/// Runs the shared-update loop over seeds, trip counts, arms and stop flags, checking results and cells.
fn assert_shared_update_results(
    run: unsafe extern "C" fn(u64, u64, u64, *mut u64, *const std::sync::atomic::AtomicU8) -> u64,
    ty: ir::Type,
) {
    use std::sync::atomic::AtomicU8;
    let mask = u64::MAX >> (u64::BITS - ty.bits());
    for seed in [0, 1, 123456789, u64::MAX, i64::MIN as u64] {
        for trips in [0, 1, 2, 17, 257] {
            for arm in [0, 1] {
                for requested in [0, 1] {
                    let seed = seed & mask;
                    let flag = AtomicU8::new(requested);
                    let mut cells = [0_u64; 2];
                    let expected = (0..if requested == 0 { trips } else { 0 })
                        .fold(seed, |value, _| {
                            (value >> 1) ^ if value & 1 != 0 { FEEDBACK } else { 0 }
                        });
                    assert_eq!(
                        unsafe { run(seed, trips, arm, cells.as_mut_ptr(), &flag) },
                        expected
                    );
                    let expected_cells = if requested != 0 || trips == 0 {
                        [0, 0]
                    } else if arm != 0 {
                        [expected, 0]
                    } else {
                        [0, expected ^ STORED_MASK]
                    };
                    assert_eq!(
                        cells, expected_cells,
                        "{ty} seed{seed} trips{trips} arm{arm} stop{requested}"
                    );
                }
            }
        }
    }
}

#[test]
fn loop_carried_updates_share_branch_store_and_backedge_placement() {
    use std::sync::atomic::AtomicU8;
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I32, types::I64] {
        let function = shared_update_function(&*isa, ty);
        let mut compiler = cranelift_codegen::Context::for_function(function);
        let compiled = compiler
            .compile(
                &*isa,
                &mut cranelift_codegen::control::ControlPlane::default(),
            )
            .unwrap();
        assert_update_label_covers_stores(compiled);
        let memory = CodeMemory::new(compiled.buffer.data()).unwrap();
        assert_one_shared_producer(&compiler.func, ty);
        // SAFETY: the verified ABI takes three words and live pointers to
        // two writable words and an atomic stop byte, returning a word.
        let run = unsafe {
            std::mem::transmute::<
                *mut u8,
                unsafe extern "C" fn(u64, u64, u64, *mut u64, *const AtomicU8) -> u64,
            >(memory.pointer())
        };
        assert_shared_update_results(run, ty);
    }
}
