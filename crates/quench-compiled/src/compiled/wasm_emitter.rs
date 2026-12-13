//! The Wasm emitter: reads and writes of the compiled frame, traps, globals and callouts.

use super::*;
/// The words a callout takes as its inputs.
const CALLOUT_INPUT_WORDS: usize = 4;

pub struct Emitter<'a, 'b> {
    pub(super) guarded: bool,
    /// Per `Region`, its alias region in this function.
    pub(super) regions: [ir::AliasRegion; Region::COUNT],
    pub(super) analysis: &'a Analysis<'a>,
    pub(super) body: Body<'b>,
    pub(super) plan: &'a Plan,
    pub(super) blocks: Vec<Option<ir::Block>>,
    /// Dense ids for the compiled artifact's actual indirect call sites.
    pub(super) reference_site_ids: &'a [(usize, usize)],
    /// Selects the diagnostics ABI at compile time; both ABIs carry site ids.
    pub(super) diagnostics_enabled: bool,
    pub(super) base: ir::Value,
    /// The memory's exact length for checked accesses and bulk operations.
    pub(super) length: Option<ir::Value>,
    /// Whether this function may grow the memory (`wasm_growth`): if not, `length` holds for its
    /// whole activation even where callouts may refresh the context's length.
    pub(super) grows: bool,
    pub(super) memory: MemoryArguments,
    pub(super) trap_blocks: [Option<ir::Block>; TRAPS.len()],
    /// Per callee, its imported name in this function.
    pub(super) callees: Vec<Option<ir::FuncRef>>,
    pub(super) callout_signature: Option<ir::SigRef>,
    pub(super) plans: &'a [Option<Plan>],
    pub(super) call_conv: cranelift_codegen::isa::CallConv,
    pub(super) instructions: &'a [WideInstruction],
    /// Registers some branch table dispatches on.
    pub(super) selectors: Vec<u16>,
    /// Selectors known to hold an i32 constant since the current block began.
    pub(super) known: Vec<(u16, i32)>,
    /// Threaded copies by (target, selector, value); `None` where none fits.
    pub(super) threads: Vec<((usize, u16, i32), Option<ir::Block>)>,
    /// Copies to emit once the function body is done.
    pub(super) pending: Vec<(ir::Block, Thread)>,
    /// While a copy emits a branch, the block standing in for one target.
    pub(super) redirect: Option<(usize, ir::Block)>,
    /// Whether jumps may enter threaded copies (not from within one).
    pub(super) threading: bool,
    /// The innermost loops to unroll, by latch (`unrollable_loops`).
    pub(super) unrolled: Vec<Option<UnrolledLoop>>,
    /// While a latch of an unrolled loop is emitted: its header and the copy its back edge
    /// enters instead, or `None` for the last copy, whose back edge returns to the header and
    /// checks for an interrupt.
    pub(super) backedge: Option<(usize, Option<ir::Block>)>,
    /// Copies of an unrolled body to emit right after its latch: the block, the loop, and the
    /// copy its back edge enters.
    pub(super) pending_copies: Vec<(ir::Block, UnrolledLoop, usize, Option<ir::Block>)>,
    /// Per register, its 128-bit SIMD variable (`Slot::Vector`), declared at its first
    /// vector definition; scalar views never hold a vector.
    pub(super) vectors: Vec<Option<Variable>>,
    /// The words a SIMD kernel callout reads its operands from and writes its result to
    /// (`compiled_simd_kernel`), made at the first callout.
    pub(super) simd_words: Option<ir::StackSlot>,
    /// The table an indirect target is being emitted for (`WasmTable`).
    pub(super) indirect: Option<wasm_table_stage::IndirectSite>,
    /// The row an indirect target just checked, which the call that follows reads again.
    pub(super) checked_row: Option<wasm_table_stage::CheckedRow>,
    /// The reference registers the instruction being emitted holds (`Plan::references`): the
    /// roots a call it makes holds (`wasm_roots`).
    pub(super) roots: &'a [u16],
    /// The instruction being emitted: a raised status of its calls takes its catch (`Plan::catches`).
    pub(super) pc: usize,
}

impl Emitter<'_, '_> {
    /// The flags of an access to `region`.
    pub(super) fn flags(&self, region: Region) -> MemFlagsData {
        MemFlagsData::trusted()
            .with_endianness(ir::Endianness::Little)
            .with_alias_region(Some(self.regions[region as usize]))
    }

    pub(super) fn read(&mut self, register: u16, kind: Kind) -> ir::Value {
        self.read_typed(register, kind.integer())
    }

    pub(super) fn write(&mut self, register: u16, kind: Kind, value: ir::Value) {
        self.write_typed(register, kind.integer(), value);
    }

    /// The register's value viewed as `ty`.
    pub(super) fn read_typed(&mut self, register: u16, ty: quench_runtime::WasmType) -> ir::Value {
        self.body.read(register, ty)
    }

    pub(super) fn zero_extend(&mut self, value: ir::Value) -> ir::Value {
        self.body.zero_extend(value)
    }

    /// Define the register as `value` of type `ty` (`Body::write`), which ends what a branch
    /// table selector was known to hold.
    pub(super) fn write_typed(
        &mut self,
        register: u16,
        ty: quench_runtime::WasmType,
        value: ir::Value,
    ) {
        self.known.retain(|(known, _)| *known != register);
        self.body.write(register, ty, value);
    }

    /// Define the register as the constant `bits` of width `kind`.
    pub(super) fn write_constant(&mut self, register: u16, kind: Kind, bits: i64) {
        use quench_runtime::staged::machine::Lane;
        self.known.retain(|(known, _)| *known != register);
        if kind == Kind::I32 && self.selectors.contains(&register) {
            self.known.push((register, bits as i32));
        }
        let (integer, float) = match kind {
            // The i32 view holds the constant zero-extended (`view_ir`).
            Kind::I32 => (
                self.raw_const(Lane::I64, i64::from(bits as u32)),
                self.raw_const(Lane::F32, bits),
            ),
            Kind::I64 | Kind::Reference => (
                self.raw_const(Lane::I64, bits),
                self.raw_const(Lane::F64, bits),
            ),
        };
        let float_type = counterpart(kind.integer());
        let variables = self.body.views(register);
        self.body
            .core
            .builder
            .def_var(variables[view(kind.integer())], integer);
        self.body
            .core
            .builder
            .def_var(variables[view(float_type)], float);
    }

    /// The kind of the `b` register of instruction `pc`.
    pub(super) fn operand_kind(&self, pc: usize) -> Kind {
        match self.plan.operand(pc) {
            Slot::Value(kind) => kind,
            Slot::Memory32Address => Kind::I64,
            _ => Kind::I32,
        }
    }

    pub(super) fn block(&mut self, pc: usize) -> ir::Block {
        *self.blocks[pc].get_or_insert_with(|| self.body.core.builder.create_block())
    }

    pub(super) fn trap_block(&mut self, trap: quench_runtime::WasmTrap) -> ir::Block {
        let index = (trap_status(trap) - 1) as usize;
        if let Some(block) = self.trap_blocks[index] {
            return block;
        }
        let block = self.body.core.builder.create_block();
        self.body.core.builder.set_cold_block(block);
        self.trap_blocks[index] = Some(block);
        block
    }

    /// Branch to the trap when `condition` is nonzero; continue otherwise.
    pub(super) fn trap_if(&mut self, condition: ir::Value, trap: quench_runtime::WasmTrap) {
        let trap = self.trap_block(trap);
        let next = self.body.core.builder.create_block();
        self.branch_if(condition, (trap, &[]), (next, &[]));
        self.body.core.builder.switch_to_block(next);
        self.body.core.builder.seal_block(next);
    }

    #[quench_macros::test_visible]
    pub(super) fn interrupt_safepoint(&mut self) {
        self.body.interrupt_safepoint();
    }

    pub(super) fn finish_traps(&mut self) {
        use quench_runtime::staged::machine::Lane;
        if let Some(block) = self.body.termination_block {
            self.body.core.builder.switch_to_block(block);
            let status = self.raw_const(Lane::I64, TERMINATED_STATUS);
            let mut values = vec![status];
            if let Some(ty) = self.plan.result {
                let kind = Kind::of(ty).expect("planned");
                values.push(self.raw_const(kind.lane(), 0));
            }
            self.leave(&values);
        }
        for (index, block) in self.trap_blocks.into_iter().enumerate() {
            let Some(block) = block else { continue };
            self.body.core.builder.switch_to_block(block);
            let status = self.raw_const(Lane::I64, index as i64 + 1);
            let mut values = vec![status];
            if let Some(ty) = self.plan.result {
                let kind = Kind::of(ty).expect("planned");
                values.push(self.raw_const(kind.lane(), 0));
            }
            self.leave(&values);
        }
    }

    /// The address of the native slot of the global bound at `slot`: the instance's global area
    /// holds it, indexed by the binding.
    pub(super) fn global_address(&mut self, slot: u32) -> ir::Value {
        use quench_runtime::staged::machine::Lane;
        let context = self.body.core.context;
        let table = self.raw_load(Lane::I64, invariant(), context, CONTEXT_GLOBALS);
        self.raw_load(
            Lane::I64,
            invariant(),
            table,
            (slot as usize * size_of::<*mut u64>()) as i32,
        )
    }

    /// The binding the `b` register of instruction `pc` holds.
    pub(super) fn binding_slot(&self, pc: usize) -> u32 {
        match self.plan.operand(pc) {
            Slot::Binding(slot) => slot,
            _ => unreachable!("planned global accesses read a binding"),
        }
    }

    /// A nonzero status from a call (a trap or a raised callout) unwinds
    /// this activation too.
    pub(super) fn propagate(&mut self, status: ir::Value) {
        let unwound = self.body.core.builder.create_block();
        self.body.core.builder.set_cold_block(unwound);
        let next = self.body.core.builder.create_block();
        self.branch_if(status, (unwound, &[]), (next, &[]));
        self.body.core.builder.switch_to_block(unwound);
        self.body.core.builder.seal_block(unwound);
        match self.plan.catches[self.pc] {
            Some(catch) => self.catch_raised(status, catch),
            None => self.leave_raised(status),
        }
        self.body.core.builder.switch_to_block(next);
        self.body.core.builder.seal_block(next);
    }

    /// An imported call: arguments go to the VM in a stack array, through
    /// the context's callout.
    pub(super) fn callout(&mut self, pc: usize, instruction: WideInstruction) {
        let Slot::Import(function) = self.plan.operand(pc) else {
            unreachable!("planned imported calls read an import reference");
        };
        let signature = self
            .analysis
            .import_signature(function)
            .expect("planned")
            .clone();
        self.callout_function(function, &signature, instruction);
    }

    /// A statically known Wasm callee that did not pass native planning still
    /// crosses the ordinary VM boundary. Its body can run interpreted (and
    /// can itself enter any compatible compiled function).
    pub(super) fn callout_known_fallback(&mut self, function: u32, instruction: WideInstruction) {
        let signature = self
            .analysis
            .signature(function)
            .expect("known signature")
            .clone();
        // `CallKnown` stores the defined-function-local index, while the
        // ordinary VM callout and function-reference lookup use Wasm's
        // absolute function index (imports first).
        let absolute_function = self
            .analysis
            .vm
            .programs
            .wasm_signatures(self.analysis.program)
            .and_then(|signatures| {
                u32::try_from(signatures.imports().len())
                    .ok()?
                    .checked_add(function)
            })
            .expect("validated known function index");
        self.callout_function(absolute_function, &signature, instruction);
    }

    fn callout_function(
        &mut self,
        function: u32,
        signature: &quench_runtime::WasmSignature,
        instruction: WideInstruction,
    ) {
        use quench_runtime::staged::machine::Lane;
        let word = types::I64.bytes();
        let signature = signature.clone();
        let slot = self.spill_callout_arguments(&signature, instruction, word);
        let result_offset = (signature.params.len() as u32 * word) as i32;
        let args = self.slot_address(slot, 0);
        let out = self.slot_address(slot, result_offset);
        let callout_signature = self.import_callout_signature();
        let context = self.body.core.context;
        let target = self.entry_target(
            crate::compiled::slow_paths::EngineEntry::WasmCallOut,
            invariant(),
            context,
            CONTEXT_CALLOUT,
        );
        let function = self.raw_const(Lane::I64, i64::from(function));
        let roots = self.root();
        let status =
            self.call_signature(callout_signature, target, &[context, function, args, out])[0];
        self.unroot(roots);
        self.propagate(status);
        self.read_callout_result(instruction, signature.results.first().copied(), out);
    }

    /// The stack slot a callout's arguments are spilled to: one word per parameter of
    /// `signature`, each zero-extended from its i32 form, read from `instruction`'s call window.
    fn spill_callout_arguments(
        &mut self,
        signature: &quench_runtime::WasmSignature,
        instruction: WideInstruction,
        word: u32,
    ) -> ir::StackSlot {
        use quench_runtime::staged::machine::{Lane, Unary};
        let words = signature.params.len() + 1;
        let slot = self
            .body
            .core
            .builder
            .create_sized_stack_slot(ir::StackSlotData::new(
                ir::StackSlotKind::ExplicitSlot,
                word * words as u32,
                word.trailing_zeros() as u8,
            ));
        let window = instruction.call_window();
        for (offset, ty) in signature.params.iter().enumerate() {
            let kind = Kind::of(*ty).expect("planned");
            let value = self.read(window.base + offset as u16, kind);
            let value = match kind {
                Kind::I32 => self.raw_unary(Unary::ZeroExtend(Lane::I64), value),
                Kind::I64 | Kind::Reference => value,
            };
            let address = self.slot_address(slot, (offset as u32 * word) as i32);
            self.raw_store(
                Lane::I64,
                MemFlagsData::trusted(),
                (value, false),
                address,
                0,
            );
        }
        slot
    }

    /// The signature of the callout, imported once per function.
    fn import_callout_signature(&mut self) -> ir::SigRef {
        match self.callout_signature {
            Some(signature) => signature,
            None => {
                let callout = call_signature::word_signature(
                    self.call_conv,
                    CALLOUT_INPUT_WORDS,
                    1,
                    types::I64,
                );
                let callout = self.body.core.builder.import_signature(callout);
                self.callout_signature = Some(callout);
                callout
            }
        }
    }

    /// Writes the result a callout left at `out` to the destination of `instruction`, narrowed to
    /// its kind; a callee with no result writes zero.
    fn read_callout_result(
        &mut self,
        instruction: WideInstruction,
        result: Option<quench_runtime::WasmType>,
        out: ir::Value,
    ) {
        use quench_runtime::staged::machine::{Lane, Unary};
        let destination = instruction.result_register();
        match result {
            Some(ty) => {
                let kind = Kind::of(ty).expect("planned");
                let bits = self.raw_load(Lane::I64, MemFlagsData::trusted(), out, 0);
                let value = match kind {
                    Kind::I32 => self.raw_unary(Unary::Narrow(Lane::I32), bits),
                    Kind::I64 | Kind::Reference => bits,
                };
                self.write(destination, kind, value);
            }
            None => self.write_constant(destination, Kind::I32, 0),
        }
    }
}
