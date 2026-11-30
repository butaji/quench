//! Building Wasm functions: the Cranelift function of each planned function, ready to compile.

use super::*;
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
        isa: &dyn cranelift_codegen::isa::TargetIsa,
        index: usize,
        plan: &Plan,
        plans: &[Option<Plan>],
        guarded: bool,
        fixed_base: Option<i32>,
        reference_site_ids: &'a [(usize, usize)],
        diagnostics_enabled: bool,
    ) -> Option<ir::Function> {
        let function = &self.code.function(index);
        let call_conv = isa.default_call_conv();
        let memory = MemoryArguments::of(fixed_base, guarded);
        let mut func = ir::Function::with_name_signature(
            UserFuncName::User(function_name(index)),
            internal_signature(memory, &plan.params, plan.result, BODY_CALL_CONV),
        );
        use quench_runtime::staged::machine::{Lane, Relation};
        let mut builder_context = quench_runtime::vm::jit_backend::builder::take_context();
        let mut builder = FunctionBuilder::new(&mut func, &mut builder_context);
        let entry = builder.create_block();
        builder.append_block_params_for_function_params(entry);
        builder.switch_to_block(entry);
        builder.seal_block(entry);
        let parameters = builder.block_params(entry).to_vec();
        let context = parameters[0];
        let mut passed = parameters[1..].iter().copied();
        // A constant base folds into each access's addressing mode and
        // frees the register a parameter would occupy.
        let base = match fixed_base {
            Some(fixed) => object_slots::emit(&mut builder).raw_const(quench_runtime::staged::machine::Lane::I64, i64::from(fixed)),
            None => passed.next().expect("a passed base"),
        };
        let length = memory
            .length
            .then(|| passed.next().expect("a passed length"));
        let grows = index >= self.grows_memory.len() || self.grows_memory.contains(index);
        let wasm_parameters = &parameters[1 + memory.count()..];
        let regions = Region::ALL.map(|region| {
            builder.func.dfg.alias_regions.insert(ir::AliasRegionData {
                user_id: region as u32,
                description: format!("{region:?}").into(),
            })
        });
        let instructions: Vec<WideInstruction> = function
            .code
            .iter()
            .map(|packed| function.widened(*packed))
            .collect();
        let mut selectors: Vec<u16> = instructions
            .iter()
            .enumerate()
            .filter(|(pc, instruction)| {
                plan.reachable(*pc) && matches!(
                    Step::of(instruction.op(), instruction.imm()),
                    Some(Step::Flow(Flow::Table))
                )
            })
            .map(|(_, instruction)| instruction.a())
            .collect();
        selectors.sort_unstable();
        selectors.dedup();
        let mut emitter = Emitter {
            guarded,
            regions,
            analysis: self,
            body: Body::new(builder, context, poll_address(&self.vm.execution_interrupt), Int32Extension::Zero),
            plan,
            blocks: vec![None; function.code.len()],
            reference_site_ids,
            diagnostics_enabled,
            base,
            length,
            grows,
            memory,
            trap_blocks: [None; TRAPS.len()],
            callees: vec![None; plans.len()],
            callout_signature: None,
            plans,
            call_conv,
            instructions: &instructions,
            selectors,
            known: Vec::new(),
            threads: Vec::new(),
            pending: Vec::new(),
            redirect: None,
            threading: true,
            unrolled: if self.unrolls {
                unrollable_loops(&instructions, plan)
            } else {
                vec![None; instructions.len()]
            },
            backedge: None,
            pending_copies: Vec::new(),
            vectors: Vec::new(),
            simd_words: None,
            indirect: None,
            checked_row: None,
            roots: &[],
            pc: 0,
        };
        // Registers start at i32 zero, as an activation's register file does, where an entry may
        // read them before writing (`entry_fill`), and the locals. Any other register is written
        // before a read on every path, so it needs no zero.
        let zeroed = crate::dispatch_fast::entry_fill(self.code, function);
        for register in (0..zeroed).chain(function.registers..function.registers.saturating_add(function.locals)) {
            emitter.write_constant(register, Kind::I32, 0);
            emitter.write_constant(register, Kind::I64, 0);
        }
        let parameter_base = function.parameter_registers.expect("planned");
        for (offset, ty) in plan.params.iter().enumerate() {
            let kind = Kind::of(*ty).expect("planned");
            emitter.write(
                parameter_base + offset as u16,
                kind,
                wasm_parameters[offset],
            );
        }
        // Each activation that calls checks the stack it may still use and polls for an
        // interrupt: unbounded depth and unbounded time both need a call (or a back edge, which
        // polls itself). A leaf (`is_leaf`) runs bounded on one small frame, under the margin its
        // caller's check left, so it enters with neither.
        let leaf = is_leaf(&instructions, plan, function.registers);
        if !leaf {
            let stack_pointer = emitter.stack_pointer();
            let limit = emitter.raw_load(Lane::I64, invariant(), context, CONTEXT_STACK_LIMIT);
            let exhausted = emitter.raw_compare(Relation::UnsignedLess, stack_pointer, limit);
            emitter.trap_if(exhausted, quench_runtime::WasmTrap::CallStackExhausted);
        }
        emitter.known.clear();
        emitter.jump(0, !leaf);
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
            if let Some(catch) = plan.catches[pc] { emitter.block(catch.target); }
        }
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
                    emitter.goto(block, &[]);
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
                emitter.goto(next, &[]);
                open = false;
            }
        }
        if open {
            return None;
        }
        emitter.threading = false;
        for (block, thread) in std::mem::take(&mut emitter.pending) {
            emitter.emit_thread(function, block, &thread);
        }
        emitter.finish_traps();
        emitter.body.core.builder.seal_all_blocks();
        emitter.body.into_builder().finalize(isa.frontend_config());
        quench_runtime::vm::jit_backend::builder::keep_context(builder_context);
        #[cfg(test)]
        BUILT_BODIES.with(|built| built.borrow_mut().push((index, func.display().to_string())));
        Some(func)
    }

    /// The C entry of `index`: unpack arguments, call through the table and
    /// store the result.
    /// The native entry of function `index` with `plan`: the trampoline a VM call enters,
    /// which loads the arguments and calls the body through the table. Built here and
    /// compiled beside the body (`compile_built_functions`), as it reads nothing but these.
    pub(super) fn build_entry(
        &self,
        isa: &dyn cranelift_codegen::isa::TargetIsa,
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
        let mut builder_context = quench_runtime::vm::jit_backend::builder::take_context();
        let mut builder = FunctionBuilder::new(&mut func, &mut builder_context);
        let (block, parameters) = quench_runtime::vm::jit_backend::builder::enter(&mut builder);
        builder.seal_block(block);
        let (context, base, length, args, out) = (
            parameters[0],
            parameters[1],
            parameters[LENGTH_PARAM],
            parameters[ARGS_PARAM],
            parameters[OUT_PARAM],
        );
        emit_entry(&mut builder, index, plan, memory, (context, base, length, args, out));
        builder.finalize(isa.frontend_config());
        quench_runtime::vm::jit_backend::builder::keep_context(builder_context);
        func
    }
}

/// The entry's body: calls the function `index` through the table with the context, the memory
/// arguments and the loaded parameters, then stores its result at `out` and leaves with its status.
fn emit_entry(
    builder: &mut FunctionBuilder<'_>,
    index: usize,
    plan: &Plan,
    memory: MemoryArguments,
    (context, base, length, args, out): (ir::Value, ir::Value, ir::Value, ir::Value, ir::Value),
) {
    use quench_runtime::staged::machine::{Lane, Unary};
    let target_signature = builder.import_signature(internal_signature(
        memory,
        &plan.params,
        plan.result,
        BODY_CALL_CONV,
    ));
    let wide_context = builder.func.dfg.value_type(context) == types::I64;
    let mut stage = object_slots::emit(builder);
    let context = if wide_context {
        context
    } else {
        stage.raw_unary(Unary::ZeroExtend(Lane::I64), context)
    };
    let mut call_args = vec![context];
    call_args.extend(memory.select(base, length));
    call_args.extend(load_arguments(&mut stage, plan, args));
    let table = stage.raw_load(Lane::I64, MemFlagsData::trusted(), context, CONTEXT_TABLE);
    let target = stage.entry_target(crate::compiled::slow_paths::EngineEntry::WasmFunctionEntry, MemFlagsData::trusted(), table, (index * ENTRY_WORD_BYTES) as i32);
    let results = stage.call_signature(target_signature, target, &call_args);
    if let Some(ty) = plan.result {
        let value = match Kind::of(ty).expect("planned") {
            Kind::I32 => stage.raw_unary(Unary::ZeroExtend(Lane::I64), results[1]),
            Kind::I64 | Kind::Reference => results[1],
        };
        stage.raw_store(Lane::I64, MemFlagsData::trusted(), (value, false), out, 0);
    }
    let status = stage.raw_unary(Unary::Narrow(Lane::I32), results[0]);
    stage.leave(&[status]);
}

/// The parameters of `plan`, loaded from the argument words at `args` and narrowed to their kinds.
fn load_arguments(stage: &mut object_slots::Emit<'_, '_>, plan: &Plan, args: ir::Value) -> Vec<ir::Value> {
    use quench_runtime::staged::machine::{Lane, Unary};
    let mut values = Vec::new();
    for (offset, ty) in plan.params.iter().enumerate() {
        let raw = stage.raw_load(Lane::I64, MemFlagsData::trusted(), args, (offset * ENTRY_WORD_BYTES) as i32);
        values.push(match Kind::of(*ty).expect("planned") {
            Kind::I32 => stage.raw_unary(Unary::Narrow(Lane::I32), raw),
            Kind::I64 | Kind::Reference => raw,
        });
    }
    values
}