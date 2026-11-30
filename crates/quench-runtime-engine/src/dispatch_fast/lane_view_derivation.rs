//! dispatch_fast: lane view derivation.
#![allow(unused_imports)]
use super::*;
#[cfg(feature = "jit")]
mod record_scan;
#[cfg(feature = "jit")]
use record_scan::{scan_records, Scan, Scanned};

#[cfg(feature = "jit")]
pub(crate) fn derive_lane_view<'live>(
    function_id: u32,
    function: &Function,
    constants: &[Value],
    heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    kind: quench_runtime::bytecode::ProgramKind,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    sites: &[quench_runtime::bytecode::FieldSite],
    plan: crate::compiled::admission::RecordPlan,
    diagnostics: bool,
    proper_tail_calls: bool,
    tiers: &'static Tiers,
) -> LaneView {
    let loop_tier = plan.loop_sites;
    // A returning call is admitted by its function and host (`returning_call_admitted`), both fixed here.
    let admits_returns = quench_runtime::staged::call_complete::concrete_admits_returning_call(proper_tail_calls, function.strict);
    // Each pass below reads instructions by PC; they are decoded once, here.
    let decoded: Vec<WideInstruction> = function.instructions().collect();
    // Every backward jump observes host termination, including allocation-free
    // Wasm loops. Collection and stack-floor exits share this safepoint.

    // Only Wasm bodies access linear memory.
    let memory_register = (kind == quench_runtime::bytecode::ProgramKind::Wasm)
        .then(|| memory_register(function))
        .flatten();
    let entries = entered_records(&decoded, function.parameter_end_pc);
    // Wasm instructions, whose fusions the passes under `wasm` make, occur only in Wasm
    // bodies: JavaScript compiles to none of them.
    let wasm = kind == quench_runtime::bytecode::ProgramKind::Wasm;
    let resolves_names = function.has_dynamic_scope_access();
    // One function-wide fact, consulted per local load; it scans the whole body.
    let kept_arguments = std::cell::OnceCell::new();
    let Scanned { records, mut exits, mut reads_accumulator, mut accumulator_registers, produced } = scan_records(Scan {
        function,
        decoded: &decoded,
        constants,
        live,
        memory_register,
        entries: &entries,
        wasm,
        resolves_names,
        kept_arguments: &kept_arguments,
    });
    let mut records = records.into_boxed_slice();
    // Each record's handler before any fusion: a record still holding it
    // runs only its own instruction.
    let mut selected: Vec<*const ()> = records.iter().map(|record| record.handler).collect();
    // Whether a record's handler serves `op` with accumulator field `acc`.
    let serves = |handler: *const (), op: u16, acc: u8| {
        handler_in_lane(false, acc, usize::from(op))
            .is_some_and(|served| handler == served.handler as *const ())
    };
    // The direction and accumulator field (among `accs`) of the plain handler serving `op`
    // that `handler` is, for an instruction whose handler depends on its jump's direction.
    let plain_served = |handler: *const (), op: u16, accs: &[u8]| {
        [false, true].into_iter().find_map(|backward| {
            accs.iter().copied().find(|&acc| {
                handler_in_lane(backward, acc, usize::from(op))
                    .is_some_and(|served| handler == served.handler as *const ())
            })
            .map(|acc| (backward, acc))
        })
    };
    // Runs of vector instructions execute as one record each (`vector_region`): placed
    // before the fusions below, which then leave each region's first record alone. Only a
    // body with SIMD operators derives the liveness they read.
    let vectors = wasm
        && decoded.iter().any(|instruction| quench_runtime::staged::wasm_simd(instruction.op()) || quench_runtime::staged::wasm_simd_shuffle(instruction.op()));
    let vector_regions: Box<[vector_region::VectorRegion]> = match vectors.then(live).flatten() {
        Some(live) => vector_region::vector_regions(
            &decoded,
            constants,
            heap,
            memory_register,
            live,
            &entries,
            &exits,
            &produced,
        ),
        None => Vec::new(),
    }
    .into_boxed_slice();
    for region in &vector_regions {
        records[region.first()].handler = vector_region::region_handler() as *const ();
        records[region.first()].operand = LaneOperand { region };
    }
    if wasm {
        // A table follows its selected entry's jump, so every entry must run in
        // the lane.
        for (pc, &instruction) in decoded.iter().enumerate() {
            if quench_runtime::staged::wasm_branch_table(instruction.op())
                && quench_runtime::bytecode::branch_table_entries(pc, instruction).any(|entry| exits[entry])
            {
                records[pc].handler = exit_lane as Handler as *const ();
                exits[pc] = true;
                reads_accumulator[pc] = false;
                accumulator_registers[pc] = NO_ACCUMULATOR;
            }
        }
    }
    // A record's plain jump, with its direction.
    let jump_direction = |handler: *const ()| {
        [false, true].into_iter().find(|&backward| {
            handler_in_lane(backward, ACC_NONE, quench_runtime::staged::JUMP_ROW as usize)
                .is_some_and(|jump| handler == jump.handler as *const ())
        })
    };
    let _entry_jumps = branch_table_entry_records(&decoded);
    // A plain move or add of a constant whose next record jumps fuses with that jump
    // (`staged::FUSED_ROWS`, `fuse_rows`), except at a hot OSR latch: its jump record stays
    // visible to `install_loop_sites`, which runs before the fusion pass.
    let _then_fuses = |records: &[LaneInstruction], pc: usize| {
        pc + 1 < records.len()
            && (serves(records[pc].handler, quench_runtime::staged::MOVE_ROW, ACC_NONE) || serves(records[pc].handler, quench_runtime::staged::WASM_I32_ADD_IMMEDIATE_ROW, ACC_NONE))
            && jump_direction(records[pc + 1].handler).is_some_and(|backward| !(loop_tier && backward))
    };
    specialize_returning_binaries(&decoded, constants, &mut records);
    specialize_frame_locals(function, &mut records);
    specialize_captures(&mut records);
    // A Wasm view's records take no JavaScript context (`script_handler!`): it has no environment windows.
    let environment_window = (kind != quench_runtime::bytecode::ProgramKind::Wasm)
        .then(|| specialize_environment_window(function, &decoded, &mut records)).flatten();
    let (loops, osr_rejections) = if loop_tier && kind != quench_runtime::bytecode::ProgramKind::Wasm {
        install_loop_sites(
            function_id,
            function,
            &decoded,
            constants,
            sites,
            live,
            (diagnostics, tiers),
            &mut records,
        )
    } else {
        Default::default()
    };
    // The fused records are script handlers; Wasm bodies run none.
    if !wasm {
        specialize_constant_returns(&mut records);
        specialize_script_calls(&mut records, function.undefined_register, admits_returns);
        specialize_proved_arrays(&decoded, &mut records);
    }
    // Loop kernels take their test records last, keeping each record's final handler.
    // Every mode runs them: a loop a kernel takes keeps no tier site (`loop_sites`), since the
    // compiled tiers project the interpreter's fastest form of the loop, its kernel.
    let loop_kernels = if !wasm {
        loop_kernel::install_loop_kernels(&decoded, constants, function, &exits, &mut records, live().map(|masks| &**masks))
    } else {
        Box::default()
    };
    // Adjacent generated rows the staged pair list names run as one generated record.
    // Wasm records fuse too (a bit-field extraction then its i32 operator).
    // A plain `Binary` record with no accumulator field runs its operator's row rather than fusing
    // (`operator_row`): its operator and operand tests fold, which a fused pair's or chain's run-time
    // operator does not. Records that read the accumulator wait for the pass at the end, past the
    // accumulator hazard check, which recognizes only generated rows.
    // The int32 kinds of the registers (`int_kinds`), which pick the operator records' proven forms.
    // A loop kernel or vector region writes its registers from its own code, under no kind.
    let int_kinds = (!wasm && loop_kernels.is_empty() && vector_regions.is_empty())
        .then(|| int_kinds::analyze(&decoded, constants, live().map(|masks| &**masks), usize::from(function.registers),
            resolves_names, plan.speculates, !function.handlers.is_empty()))
        .flatten();
    let mut int_speculating = Vec::new();
    if !wasm {
        let before: Vec<*const ()> = records.iter().map(|record| record.handler).collect();
        specialize_plain_operators(&decoded, constants, &mut records, true, int_kinds.as_ref(), &mut int_speculating);
        for ((record, selected), before) in records.iter().zip(selected.iter_mut()).zip(before) {
            if record.handler != before {
                *selected = record.handler;
            }
        }
    }
    let fused = crate::jit_routes::jit().map_or_else(Vec::new, |routes| (routes.fuse)(&mut records, &decoded, constants, live().map(|masks| &**masks), loop_tier, function.handlers.is_empty()));
    let proven_counters = int_kinds.as_ref().map(|kinds| int_steps::prove_loop_steps(&decoded, constants, &mut records, kinds, &mut int_speculating)).unwrap_or_default();
    if let Some(kinds) = int_kinds.as_ref() { prove_compare_jumps(constants, &mut records, kinds, &mut int_speculating); }
    // A record reads the accumulator its predecessor produced only when control reaches it
    // from that predecessor running its own handler. A fusion replaces a record's handler, or
    // runs records ahead of it and lands past them, without carrying what the replaced or
    // skipped producers wrote (a fused postfix update skips its `IncDec` row), so a plain
    // accumulator reader within reach of a changed record reads its operand from the register.
    // A fused record that ends at the reader's predecessor publishes that predecessor's carry-out
    // (its last link's `Carried`, `fused_rows`, `chain_rows`), so it does not count as a change
    // there, as long as the link publishes the register the reader takes. A change that reports no
    // span (`fuse_target_backedges`) counts as one.
    if !wasm {
        const FUSED_REACH: usize = 6;
        let changed: Vec<bool> = records.iter().zip(&selected).map(|(record, &selected)| record.handler != selected).collect();
        let mut fused_last: Vec<Option<usize>> = vec![None; records.len()];
        for (head, last) in fused {
            fused_last[head] = Some(last);
        }
        for pc in 1..records.len() {
            let publishes = produced[pc - 1].is_some() && lane_frame::row_produces(decoded[pc - 1].op());
            // Whether the change at `head` can leave the reader at `pc` without the carry it expects.
            let hazard = |head: usize| match fused_last[head] {
                Some(last) if last + 1 < pc => false,
                Some(last) if last + 1 == pc => !publishes,
                _ => true,
            };
            if !(pc.saturating_sub(FUSED_REACH)..pc).any(|head| changed[head] && hazard(head)) {
                continue;
            }
            let op = decoded[pc].op() as u16;
            let Some((backward, _)) = plain_served(records[pc].handler, op, &[ACC_A, ACC_B, ACC_C, ACC_PAIR]) else { continue };
            if let Some(plain) = handler_in_lane(backward, ACC_NONE, usize::from(op)) {
                records[pc].handler = plain.handler as *const ();
            }
        }
    }
    // Last, so the fusions above and the accumulator check see each record's generated row.
    if !wasm {
        specialize_plain_operators(&decoded, constants, &mut records, false, None, &mut int_speculating);
        specialize_register_operands(&mut records);
    }
    let min_run = if closes_loop(&decoded, &exits) {
        LANE_ENTRY_MIN_RUN
    } else {
        LANE_ENTRY_MIN_CALL_RUN
    };
    // A resumed JavaScript loop body's straight tail jumps back to its head, so its run
    // continues there; a Wasm body resumes nowhere, and following its jumps only made more
    // of its PCs entries, whose lane runs a `return_call` chain left at once (TOD-19:
    // `return_call_ref.wast` 510 -> 797 ms).
    let runs = runs_ahead_in_lane(&decoded, &exits, min_run, !wasm);
    let mut entries = vec![0u64; runs.len().div_ceil(u64::BITS as usize)];
    for (pc, (run, reads)) in runs.iter().zip(&reads_accumulator).enumerate() {
        if *run >= min_run && !reads {
            entries[pc / u64::BITS as usize] |= 1 << (pc % u64::BITS as usize);
        }
    }
    let entries = entries.into_boxed_slice();
    let returns_from_entry = reads_accumulator.first() == Some(&false) && entry_run_returns(&decoded, &exits);
    let activation = ActivationShape::of(function);
    let hinted_records = |names: bool| -> Box<[u32]> {
        decoded
            .iter()
            .enumerate()
            .filter(|&(pc, instruction)| {
                holds_field_hint(instruction.op())
                    && is_global_name_access(instruction.op()) == names
                    && !loops.iter().any(|site| site.hookable && site.header as usize == pc)
            })
            .map(|(pc, _)| pc as u32)
            .collect()
    };
    let (field_records, name_records) = (hinted_records(false), hinted_records(true));
    let string_case_filters = string_case_filter::specialize(heap, constants, &decoded, &mut records);
    let records = Records::new(records, decoded.iter().fold(false, |seen, instruction| seen || has_operand_feedback(instruction.op())));
    seed_declared_feedback(function, &records);
    // Whether a record may read a field through `this`: the trusted rows' sites (`note_lane_this`).
    let this_rows = decoded.iter().any(|instruction| {
        matches!(instruction.op(), quench_runtime::bytecode::Op::SetThisField | quench_runtime::bytecode::Op::SetThisFieldStrict | quench_runtime::bytecode::Op::CallThisMethod)
            || match instruction.field_lookup() {
                Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) => base == quench_runtime::bytecode::FieldBase::THIS,
                Some(quench_runtime::bytecode::FieldLookup::Site(index)) => sites.get(index).is_none_or(|site| site.base == quench_runtime::bytecode::FieldBase::THIS),
                None => false,
            }
            || [instruction.a(), instruction.b(), instruction.c()].into_iter().any(|word| {
                let operand = Operand(word);
                operand.kind() == Some(quench_runtime::bytecode::OperandKind::Field) && sites.get(usize::from(operand.payload())).is_none_or(|site| site.base == quench_runtime::bytecode::FieldBase::THIS)
            })
    });
    let first = records.base();
    // The first loop closing at a backedge owns it, as a front-to-back search would find it.
    let mut loop_at_backedge: Vec<(u32, u32)> = loops.iter().enumerate().map(|(index, site)| (site.backedge, index as u32)).collect();
    loop_at_backedge.sort_unstable();
    loop_at_backedge.dedup_by_key(|&mut (backedge, _)| backedge);
    LaneView {
        records,
        entries,
        tiers,
        memory_register,
        activation,
        this_rows,
        target_body: std::cell::OnceCell::new(),
        _string_case_filters: string_case_filters,
        environment_window,
        returns_from_entry,
        loops,
        loop_at_backedge: loop_at_backedge.into_boxed_slice(),
        vector_regions,
        _loop_kernels: loop_kernels.into_iter().map(|kernel| kernel as Box<dyn std::any::Any>).collect(),
        start: std::cell::Cell::new(first),
        prologue: std::cell::UnsafeCell::new(LaneInstruction {
            handler: std::ptr::null(),
            operand: LaneOperand { imm: 0 },
            a: 0,
            b: 0,
            c: 0,
            call_link: std::cell::Cell::new(NO_CALL_LINK),
            mode: 0,
        }),
        tier_direct: std::cell::Cell::new(None),
        tier: std::cell::OnceCell::new(),
        entry: crate::compiled::entry_cell::EntryCell::new(),
        accumulator_registers: accumulator_registers.into_boxed_slice(),
        plain_backward_jump_sites: decoded
            .iter()
            .enumerate()
            .filter(|(pc, instruction)| quench_runtime::staged::jumps(instruction.op()) && instruction.jump_target() <= *pc as u32)
            .count(),
        osr_rejections: (!osr_rejections.is_empty())
            .then(|| osr_rejections.into_boxed_slice()),
        field_records,
        name_records,
        int_speculating: int_speculating.into_boxed_slice(),
        proven_counters: proven_counters.into_boxed_slice(),
        speculative_registers: int_kinds.as_ref().map(|kinds| kinds.speculative().collect()).unwrap_or_default(),
    }
}