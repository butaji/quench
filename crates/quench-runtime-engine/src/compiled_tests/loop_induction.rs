//! Compiled-tier regressions: loop induction.

use super::*;

#[test]
fn rotated_countdown_preserves_empty_loops_and_early_exit_values() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I8, types::I16, types::I32, types::I64] {
      for observe_counter in [false, true] {
        let mut signature = Signature::new(isa.default_call_conv());
        signature.params.extend([AbiParam::new(types::I64); 3]);
        signature.returns.push(AbiParam::new(types::I64));
        let mut function = ir::Function::with_name_signature(UserFuncName::testcase("rotated_counter"), signature);
        let mut context = FunctionBuilderContext::new();
        let mut builder = FunctionBuilder::new(&mut function, &mut context);
        let entry = builder.create_block();
        let header = builder.create_block();
        let body = builder.create_block();
        let advance = builder.create_block();
        let exit = builder.create_block();
        builder.append_block_params_for_function_params(entry);
        builder.append_block_param(header, ty);
        builder.append_block_param(header, ty);
        builder.switch_to_block(entry);
        let args = builder.block_params(entry).to_vec();
        let mut words = Vec::new();
        for value in args { words.push(if ty == types::I64 { value } else { builder.ins().ireduce(ty, value) }); }
        let zero = builder.ins().iconst(ty, 0);
        builder.ins().jump(header, &[words[0].into(), zero.into()]);
        builder.switch_to_block(header);
        let counter = builder.block_params(header)[0];
        let checksum = builder.block_params(header)[1];
        let more = builder.ins().icmp(IntCC::SignedLessThan, counter, words[1]);
        builder.ins().brif(more, body, &[], exit, &[]);
        builder.switch_to_block(body);
        let stopped = builder.ins().icmp(IntCC::Equal, if observe_counter { counter } else { checksum }, words[2]);
        builder.ins().brif(stopped, exit, &[], advance, &[]);
        builder.switch_to_block(advance);
        let updated = if observe_counter { builder.ins().bxor(checksum, counter) }
            else { builder.ins().iadd_imm_u(checksum, 1) };
        let next = builder.ins().iadd_imm_u(counter, 1);
        builder.ins().jump(header, &[next.into(), updated.into()]);
        builder.switch_to_block(exit);
        let result = builder.ins().iadd(counter, checksum);
        let result = if ty == types::I64 { result } else { builder.ins().uextend(types::I64, result) };
        builder.ins().return_(&[result]);
        builder.seal_all_blocks();
        builder.finalize(isa.frontend_config());
        if !observe_counter {
            let converted = quench_runtime::vm::jit_backend::compile_function_reading(function.clone(), &*isa, None, false, |_, native| {
                let cfg = cranelift_codegen::flowgraph::ControlFlowGraph::with_function(native);
                let dom = cranelift_codegen::dominator_tree::DominatorTree::with_function(native, &cfg);
                let mut loops = cranelift_codegen::loop_analysis::LoopAnalysis::new();
                loops.compute(native, &cfg, &dom);
                Ok(native.layout.blocks().filter(|&block| loops.innermost_loop(block).is_some())
                    .flat_map(|block| native.layout.block_insts(block))
                    .any(|inst| native.dfg.insts[inst].opcode() == ir::Opcode::Isub))
            }).unwrap();
            assert!(converted, "{ty}: rotated loop must use shared countdown lowering");
        }
        let code = compile_native_function(function, isa.as_ref(), usize::MAX, CodeMemory::new).unwrap();
        let run = unsafe { std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64, u64) -> u64>(code.pointer()) };
        let sign_bit = 1_u64 << (ty.bits() - 1);
        let mask = u64::MAX >> (u64::BITS - ty.bits());
        let signed = |value:u64| ((value << (u64::BITS - ty.bits())) as i64) >> (u64::BITS - ty.bits());
        for start in [0, 1, sign_bit - 1, sign_bit, sign_bit + 1, mask] {
            for bound in [0, 1, sign_bit - 1, sign_bit, mask] {
                for distance in [0, 1, 17, mask.min(257)] {
                    let stop = if observe_counter { start.wrapping_add(distance) & mask } else { distance & mask };
                    let (mut counter, mut checksum) = (start, 0);
                    while signed(counter) < signed(bound) && (if observe_counter { counter } else { checksum }) != stop {
                        checksum = if observe_counter { checksum ^ counter } else { checksum.wrapping_add(1) & mask };
                        counter = counter.wrapping_add(1) & mask;
                    }
                    assert_eq!(unsafe { run(start, bound, stop) }, counter.wrapping_add(checksum) & mask,
                        "{ty}: start={start:x} bound={bound:x} stop={stop:x}");
                }
            }
        }
      }
    }
}

#[test]
fn countdown_induction_preserves_words_checkpoints_and_labels() {
    use cranelift_codegen::settings::Configurable;
    use std::sync::atomic::AtomicU8;
    const MAX_EXECUTED_TRIPS: u128 = 257;
    const PREVIOUS_LABEL: u32 = 0;
    const NEXT_LABEL: u32 = 1;
    const PREVIOUS_USE: u32 = 101;
    const NEXT_USE: u32 = 102;
    let mut flags = cranelift_codegen::settings::builder();
    flags.set("opt_level", "speed").unwrap();
    flags.set("enable_verifier", "true").unwrap();
    flags.set("machine_code_cfg_info", "true").unwrap();
    let isa = cranelift_native::builder().unwrap().finish(cranelift_codegen::settings::Flags::new(flags)).unwrap();
    let mut executions = 0;
    let mut optimized = 0;
    for ty in [types::I8, types::I16, types::I32, types::I64] {
        let width = ty.bits();
        let mask = u64::MAX >> (u64::BITS - width);
        let min = if width == i64::BITS { i64::MIN } else { -(1_i64 << (width - 1)) };
        let max = if width == i64::BITS { i64::MAX } else { (1_i64 << (width - 1)) - 1 };
        let starts: Vec<_> = if ty == types::I8 { (min..=max).collect() }
            else { vec![min, min + 1, -7, -1, 0, 1, max - 17, max - 1] };
        for step in [1_i64, -1] { for &start in &starts {
            let mut signature = Signature::new(isa.default_call_conv());
            signature.params.extend([AbiParam::new(types::I64); 3]);
            signature.returns.push(AbiParam::new(types::I64));
            let mut function = ir::Function::with_name_signature(UserFuncName::testcase("countdown_words"), signature);
            function.collect_debug_info();
            let mut context = FunctionBuilderContext::new();
            let mut builder = FunctionBuilder::new(&mut function, &mut context);
            let entry = builder.create_block();
            let header = builder.create_block();
            let comparison = builder.create_block();
            let backedge = builder.create_block();
            let empty = builder.create_block();
            let done = builder.create_block();
            let interrupted = builder.create_block();
            builder.append_block_params_for_function_params(entry);
            builder.append_block_param(header, ty);
            builder.switch_to_block(entry);
            builder.set_srcloc(ir::SourceLoc::new(0));
            let args = builder.block_params(entry).to_vec();
            let bound = if ty == types::I64 { args[0] } else { builder.ins().ireduce(ty, args[0]) };
            let initial = builder.ins().iconst(ty, start);
            let condition = if step > 0 { IntCC::SignedLessThan } else { IntCC::SignedGreaterThan };
            let enters = builder.ins().icmp(condition, initial, bound);
            builder.ins().brif(enters, header, &[initial.into()], empty, &[]);
            builder.switch_to_block(header);
            let previous = builder.block_params(header)[0];
            builder.set_val_label(previous, ir::ValueLabel::from_u32(PREVIOUS_LABEL));
            let next = builder.ins().iadd_imm_u(previous, step);
            builder.set_val_label(next, ir::ValueLabel::from_u32(NEXT_LABEL));
            let requested = builder.ins().atomic_load(types::I8, MemFlagsData::trusted(), args[1]);
            builder.ins().brif(requested, interrupted, &[], comparison, &[]);
            builder.switch_to_block(comparison);
            let continues = builder.ins().icmp(condition, next, bound);
            builder.ins().brif(continues, backedge, &[], done, &[]);
            builder.switch_to_block(backedge);
            builder.ins().jump(header, &[next.into()]);
            let widen = |builder: &mut FunctionBuilder<'_>, value| if ty == types::I64 { value }
                else { builder.ins().uextend(types::I64, value) };
            for block in [interrupted, done] {
                builder.switch_to_block(block);
                builder.set_srcloc(ir::SourceLoc::new(PREVIOUS_USE));
                let old = widen(&mut builder, previous);
                builder.ins().store(MemFlagsData::trusted(), old, args[2], 0);
                builder.set_srcloc(ir::SourceLoc::new(NEXT_USE));
                let new = widen(&mut builder, next);
                builder.ins().store(MemFlagsData::trusted(), new, args[2], std::mem::size_of::<u64>() as i32);
                builder.set_srcloc(ir::SourceLoc::new(0));
                builder.ins().return_(&[new]);
            }
            builder.switch_to_block(empty);
            let initial = widen(&mut builder, initial);
            builder.ins().store(MemFlagsData::trusted(), initial, args[2], 0);
            builder.ins().store(MemFlagsData::trusted(), initial, args[2], std::mem::size_of::<u64>() as i32);
            builder.ins().return_(&[initial]);
            builder.seal_all_blocks(); builder.finalize(isa.frontend_config());
            let mut compiler = cranelift_codegen::Context::for_function(function);
            compiler.compile(&*isa, &mut Default::default()).unwrap();
            let code = compiler.compiled_code().unwrap();
            let memory = CodeMemory::new(code.buffer.data()).unwrap();
            for (label, location) in [(PREVIOUS_LABEL, PREVIOUS_USE), (NEXT_LABEL, NEXT_USE)] {
                let uses: Vec<_> = code.buffer.get_srclocs_sorted().iter().filter(|source|
                    source.loc == ir::MaybeRelSourceLoc::abs(ir::SourceLoc::new(location)) && source.start < source.end).collect();
                if uses.is_empty() { continue; }
                let ranges = code.value_labels_ranges.get(&ir::ValueLabel::from_u32(label)).unwrap_or_else(||
                    panic!("{ty} start{start} missing label{label}: {:?}\n{}", compiler.func.dfg.values_labels, compiler.func));
                for source in uses {
                    assert!(ranges.iter().any(|range| range.start <= source.start && source.start < range.end),
                        "{ty} start{start} label{label} at{}: {ranges:?}", source.start);
                }
            }
            let native = &compiler.func;
            let cfg = cranelift_codegen::flowgraph::ControlFlowGraph::with_function(native);
            let dom = cranelift_codegen::dominator_tree::DominatorTree::with_function(native, &cfg);
            let mut loops = cranelift_codegen::loop_analysis::LoopAnalysis::new();
            loops.compute(native, &cfg, &dom);
            let hot: Vec<_> = native.layout.blocks().filter(|block| loops.innermost_loop(*block).is_some())
                .flat_map(|block| native.layout.block_insts(block)).collect();
            let countdown = hot.iter().filter(|inst| native.dfg.insts[**inst].opcode() == ir::Opcode::Isub).count();
            if start == 0 || (step > 0 && start == min) { assert_eq!(countdown, 1, "{native}"); }
            if countdown != 0 {
                assert_eq!(countdown, 1, "{native}");
                assert!(!hot.iter().any(|inst| matches!(native.dfg.insts[*inst], ir::InstructionData::IntCompare {
                    cond: IntCC::SignedLessThan | IntCC::SignedGreaterThanOrEqual
                        | IntCC::SignedGreaterThan | IntCC::SignedLessThanOrEqual, .. })), "{native}");
                optimized += 1;
            }
            // SAFETY: the verified ABI takes a word, a live atomic byte,
            // and two writable word cells, returning one word.
            let run = unsafe { std::mem::transmute::<*mut u8,
                unsafe extern "C" fn(u64, *const AtomicU8, *mut u64) -> u64>(memory.pointer()) };
            let bounds: Vec<_> = if ty == types::I8 { (min..=max).collect() } else {
                [min, start.saturating_sub(17), start.saturating_sub(2), start.saturating_sub(1), start, start.saturating_add(1), start.saturating_add(2),
                    start.saturating_add(17), max].into_iter().filter(|bound| *bound >= min && *bound <= max).collect()
            };
            for bound in bounds { for requested in [0_u8, 1] {
                let distance = ((i128::from(bound) - i128::from(start)) * i128::from(step)).max(0) as u128;
                let enters = distance != 0;
                if requested == 0 && distance > MAX_EXECUTED_TRIPS { continue; }
                let expected = if !enters { start } else if requested != 0 { start + step } else { bound };
                let previous = if !enters || requested != 0 { start } else { bound - step };
                let flag = AtomicU8::new(requested);
                let mut cells = [0_u64; 2];
                assert_eq!(unsafe { run(bound as u64 & mask, &flag, cells.as_mut_ptr()) }, expected as u64 & mask,
                    "{ty} start{start} bound{bound} step{step} request{requested}");
                assert_eq!(cells, [previous as u64 & mask, expected as u64 & mask]);
                executions += 1;
            }}
        }}
    }
    assert!(executions >= (1_usize << u8::BITS) * (1_usize << u8::BITS) * 4);
    assert!(optimized >= 3 * 4, "each width must optimize both directions from zero and increasing from signed minimum");
}

#[test]
fn scalar_core_binds_poll_pointer_before_loop_but_keeps_atomic_reads() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let signature = native_entry_signature(isa.pointer_type(), isa.default_call_conv());
    let mut native = ir::Function::with_name_signature(UserFuncName::testcase("bound_poll"), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut native, &mut context);
    let entry = builder.create_block();
    let header = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let activation = builder.block_params(entry)[0];
    // The old address establishes fault-poll availability, not executable identity.
    let interrupt = quench_runtime::ExecutionInterrupt::default();
    let Some(address) = poll_address(&interrupt) else { return };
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
    assert_eq!(owners.len(), 1, "bind the activation's pointer once before the loop");
    let polls: Vec<_> = native.layout.block_insts(header).filter(|&inst|
        native.dfg.insts[inst].opcode() == ir::Opcode::AtomicLoad).collect();
    assert_eq!(polls.len(), 2, "poll reads must remain separate observable operations");
    for inst in polls { assert_eq!(native.dfg.inst_args(inst), &[owners[0]]); }
}

#[test]
fn sparse_analysis_states_preserve_register_joins() {
    assert_eq!(Slot::Memory32Address.join(Slot::Memory32Address), Slot::Memory32Address);
    assert_eq!(Slot::Memory32Address.join(Slot::Value(Kind::I64)), Slot::Value(Kind::I64));
    assert_eq!(Slot::Value(Kind::I64).join(Slot::Memory32Address), Slot::Value(Kind::I64));
    assert_eq!(Slot::Memory32Address.join(Slot::DEFAULT), Slot::Conflict);
    const FACTS: [Slot; 9] = [
        Slot::DEFAULT,
        Slot::Value(Kind::I64),
        Slot::Memory32Address,
        Slot::Vector,
        Slot::Binding(7),
        Slot::Memory,
        Slot::Import(9),
        Slot::IndirectReference {
            signature: 11,
            table: 13,
        },
        Slot::Conflict,
    ];
    let states = FACTS
        .iter()
        .flat_map(|first| {
            FACTS.iter().flat_map(move |second| {
                FACTS.iter().map(move |third| vec![*first, *second, *third])
            })
        })
        .collect::<Vec<_>>();
    let sparse = |dense: &[Slot]| {
        let registers = u16::try_from(dense.len()).expect("small test state");
        let mut state = AnalysisState::new();
        for (index, slot) in dense.iter().copied().enumerate() {
            state
                .set(
                    u16::try_from(index).expect("small test register"),
                    registers,
                    slot,
                )
                .expect("register in range");
        }
        state
    };

    for left in &states {
        for right in &states {
            let mut expected = left.clone();
            let mut changed = false;
            for (slot, incoming) in expected.iter_mut().zip(right) {
                let joined = slot.join(*incoming);
                changed |= joined != *slot;
                *slot = joined;
            }

            let mut actual = sparse(left);
            assert_eq!(actual.join_from(&sparse(right)), changed);
            for (index, expected) in expected.iter().copied().enumerate() {
                assert_eq!(actual.get(index as u16, 3), Some(expected));
            }
        }
    }

    // Once a loop backedge turns a fact into Conflict, later iterations
    // must not make it precise again.
    let mut loop_state = AnalysisState::new();
    let mut incoming = AnalysisState::new();
    incoming
        .set(0, 1, Slot::Value(Kind::I64))
        .expect("register in range");
    assert!(loop_state.join_from(&incoming));
    assert_eq!(loop_state.get(0, 1), Some(Slot::Conflict));
    assert!(!loop_state.join_from(&AnalysisState::new()));
    assert!(!loop_state.join_from(&incoming));
    assert_eq!(loop_state.get(0, 1), Some(Slot::Conflict));
    assert_eq!(loop_state.get(1, 1), None);

    loop_state
        .set(0, 1, Slot::DEFAULT)
        .expect("register in range");
    assert_eq!(loop_state.get(0, 1), Some(Slot::DEFAULT));
}
