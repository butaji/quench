//! One residual function's Cranelift code (`lower`): a block per reached instruction, its
//! registers as variables of the kind each holds there (`kinds`), and on every edge the
//! widening its target's kinds ask for (an int32 that joins a Number). The emitter's parts live in
//! child modules: control flow (`flow`), faults (`faults`), conversions (`conform`), values
//! (`values`), operator plans (`plans`), calls (`calls`) and growing arrays (`growing`).
use super::builtins;
use super::kinds::{self, Argc, Context, FunctionKinds, RANK_INT32, RANK_NUMBER, Val};
use super::lower::{EDGES, Edge, Key, Module, Variables};
use super::ops;
use quench_layers::engine::closed::{self, Absence, ClosedPlans, Rep};
use quench_layers::engine::closed_code::{
    self as code,
    frontend::FunctionBuilder,
    ir::{self, types},
};
use quench_runtime::bytecode::{
    ControlFlowLayout, ImmediateRole, Op, Operand, OperandKind, RegisterWindow, WideInstruction,
};
use quench_runtime::staged::meaning;
use quench_runtime::staged::meaning_residual;
use quench_runtime::staged::sealed;
use quench_runtime::staged::{
    Arguments, Callee, Domain, Invocation, NumberOperation, Operation, Overflow, Receiver,
};
use quench_runtime::tier_surface::Native;

#[path = "emit/calls.rs"]
mod calls;
#[path = "emit/conform.rs"]
mod conform;
#[path = "emit/faults.rs"]
mod faults;
#[path = "emit/flow.rs"]
mod flow;
#[path = "emit/growing.rs"]
mod growing;
#[path = "emit/plans.rs"]
mod plans;
#[path = "emit/values.rs"]
mod values;

pub(super) use conform::absent;

/// A value as the code holds it: nothing for a value the build knows, a number of a rank, or
/// an argument's bytes and length (a null pointer for `undefined`).
#[derive(Clone, Copy)]
pub(super) enum Held {
    Known,
    Number(ir::Value, u8),
    Bytes(ir::Value, ir::Value),
    /// An object's address, or 0 for `null`.
    Pointer(ir::Value),
    /// A boolean byte.
    Boolean(ir::Value),
}

pub(super) struct Emitter<'a, 'f> {
    pub(super) module: &'a Module<'a>,
    pub(super) data: &'a mut crate::aot::replay::Data,
    pub(super) b: &'a mut FunctionBuilder<'f>,
    pub(super) index: u32,
    pub(super) kinds: &'a FunctionKinds,
    pub(super) code: Vec<WideInstruction>,
    pub(super) registers: usize,
    pub(super) blocks: Vec<Option<ir::Block>>,
    /// The instruction a fused branch consumed (`register_emit::value_flow`): no predecessor reaches it, so it is not emitted.
    pub(super) skipped: Option<usize>,
    pub(super) vars: Variables,
    /// The fields of `this` a store makes available to the reads after it (`field_cache`).
    pub(super) fields: super::field_cache::FieldCache,
    /// Whether a call was emitted at a pc the field table does not kill at (`note_call`); the function then fails.
    pub(super) call_unkilled: bool,
    pub(super) edges: Vec<Option<ir::FuncRef>>,
    /// What `after` hands `kinds::transfer` to gather, which the lowering drops.
    scratch: std::cell::RefCell<kinds::Out>,
    /// The pc of the instruction being lowered: a call there is protected where a handler's range holds it.
    pub(super) at: usize,
    provenance: Provenance,
    /// The loops emitted twice (`loop_copy`), and the copy whose fast span is being emitted.
    pub(super) copies: Vec<super::loop_copy::Copy>,
    pub(super) active: Option<usize>,
}

/// Where a residual's instructions came from (the pure-win certificate, measured on the output): lowered by
/// their staged row (`closed::step`), folded away by a Static fact (`decided`), or by a hand-written arm.
/// The hand-written lowerings are counted by opcode name, so the report names what is left to derive.
#[derive(Clone, Debug, Default)]
pub(crate) struct Provenance {
    pub(crate) row: usize,
    pub(crate) folded: usize,
    pub(crate) hand: std::collections::BTreeMap<&'static str, usize>,
}

impl std::ops::AddAssign for Provenance {
    fn add_assign(&mut self, other: Self) {
        self.row += other.row;
        self.folded += other.folded;
        for (op, count) in other.hand {
            *self.hand.entry(op).or_default() += count;
        }
    }
}

/// The variables of a function's registers, locals and grown arrays' headers.
fn variables(module: &Module<'_>) -> Variables {
    Variables::new(
        module.pointer,
        module
            .analysis
            .facts
            .grown
            .iter()
            .map(|(site, _)| *site)
            .collect(),
    )
}

/// The gathering scratch of `kinds::transfer`: no calls yet, and the analysis's facts.
fn scratch(module: &Module<'_>) -> std::cell::RefCell<kinds::Out> {
    std::cell::RefCell::new(kinds::Out {
        calls: Vec::new(),
        facts: module.analysis.facts.clone(),
    })
}

impl<'a, 'f> Emitter<'a, 'f> {
    pub(super) fn new(
        module: &'a Module<'a>,
        data: &'a mut crate::aot::replay::Data,
        b: &'a mut FunctionBuilder<'f>,
        index: u32,
        kinds: &'a FunctionKinds,
    ) -> Result<Self, String> {
        let bodies = &module.analysis.bodies;
        let code: Vec<WideInstruction> = bodies.code(index).to_vec();
        let catches = !module
            .program
            .function(bodies.origin(index))
            .handlers
            .is_empty();
        let this_object = matches!(kinds.this, Val::Object(_) | Val::Ref(_));
        let fields = super::field_cache::FieldCache::of(&code, &kinds.states, this_object, catches);
        let blocks = flow::entry_blocks(b, module, index, kinds, &code);
        let copies = super::loop_copy::build(b, &blocks, super::loop_version::plan(module, kinds));
        Ok(Self {
            module,
            data,
            b,
            index,
            kinds,
            code,
            registers: bodies.registers(index),
            blocks,
            vars: variables(module),
            fields,
            call_unkilled: false,
            edges: vec![None; EDGES.len()],
            scratch: scratch(module),
            provenance: Provenance::default(),
            at: 0,
            skipped: None,
            copies,
            active: None,
        })
    }

    /// Emits the function and finishes its builder: where its instructions came from.
    pub(super) fn run(mut self) -> Result<Provenance, String> {
        let entry = self.b.create_block();
        self.b.append_block_params_for_function_params(entry);
        self.b.switch_to_block(entry);
        self.parameters(entry)?;
        self.define_forwarded_fields();
        if self.index == self.module.analysis.entry {
            self.entry_edges();
        }
        if self.kinds.region {
            let mark = self.edge_call(Edge::ArenaMark, &[])[0];
            let var = self.vars.get(self.b, Key::Mark);
            self.b.def_var(var, mark);
        }
        self.environment_record()?;
        let first = self.edge_block(None, 0).ok_or("an empty function")?;
        code::jump(self.b, first, &[]);
        self.emit_instructions()?;
        for copy in 0..self.copies.len() {
            self.emit_copy(copy)?;
        }
        if self.call_unkilled {
            return Err(format!(
                "function {} calls where its field table does not kill",
                self.index
            ));
        }
        self.b.seal_all_blocks();
        Ok(self.provenance)
    }

    /// Every forwarded field's variable is defined on entry, so no path reads it undefined.
    fn define_forwarded_fields(&mut self) {
        for atom in self.fields.atoms().to_vec() {
            let var = self.vars.get(self.b, Key::Field(atom));
            let zero = code::constant(self.b, self.module.pointer, 0);
            self.b.def_var(var, zero);
        }
    }

    /// Lowers every reached instruction, entering its block first; a refusal names where it is.
    fn emit_instructions(&mut self) -> Result<(), String> {
        for pc in 0..self.code.len() {
            if self.kinds.states[pc].is_none() || self.skipped == Some(pc) {
                continue;
            }
            if let Some(block) = self.blocks[pc] {
                self.enter_block(block, pc);
            }
            // A refusal names where it is, unless the row that refused named it already.
            let index = self.index;
            self.instruction(pc)
                .map_err(|refusal| match refusal.contains(" pc ") {
                    true => refusal,
                    false => format!("{refusal} (function {index} pc {pc})"),
                })?;
        }
        Ok(())
    }

    pub(super) fn state(&self, pc: usize) -> Result<Vec<Val>, String> {
        self.kinds.states[pc]
            .clone()
            .ok_or_else(|| "an unreached instruction".into())
    }

    /// What `kinds` reads beside an instruction of this function.
    pub(super) fn context(&self) -> Context<'_> {
        let analysis = &self.module.analysis;
        Context {
            program: self.module.program,
            bodies: &analysis.bodies,
            functions: &analysis.functions,
            registers: self.registers,
            function: self.index,
            this: &self.kinds.this,
            facts: &analysis.facts,
        }
    }

    /// The kinds after the instruction at `pc` (`kinds::transfer`).
    pub(super) fn after(&self, pc: usize) -> Result<Vec<Val>, String> {
        let mut state = self.state(pc)?;
        let mut scratch = self.scratch.borrow_mut();
        scratch.calls.clear();
        kinds::transfer(
            &self.context(),
            pc,
            self.code[pc],
            &mut state,
            &self.kinds.relations[pc],
            &mut scratch,
        )?;
        Ok(state)
    }

    /// Counts `instruction` as lowered by a hand-written arm (`Provenance`).
    fn hand(&mut self, instruction: WideInstruction) {
        *self
            .provenance
            .hand
            .entry(Op::NAMES[instruction.op() as usize])
            .or_default() += 1;
    }

    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: chooses folded, row or fallback emission by hand for each instruction, instead of asking the row.
    // Delete by: the emit projection of the staged row, through the emit driver (compiled/emit_machine), should choose the path.
    pub(super) fn instruction(&mut self, pc: usize) -> Result<(), String> {
        self.at = pc;
        self.vars.steps = self.step_reads(pc);
        let state = self.state(pc)?;
        let (instruction, returning) = self.code[pc].split_return();
        if let Some(handler) = self.handler(pc) {
            self.own_fault(pc, &state, instruction, handler)?;
        }
        if let Some(only) = self.decided(pc, instruction) {
            self.provenance.folded += 1;
            return self.jump(pc, only);
        }
        if self.step(pc, &state, instruction, returning)? {
            self.provenance.row += 1;
            return Ok(());
        }
        let emitted = self.b.func.dfg.num_insts();
        if meaning::is_jump_binary_false(instruction) {
            return Err("a comparison its row leaves".into());
        }
        let value = self
            .value(&state, instruction)
            .map_err(|reason| format!("{reason} (function {} pc {pc})", self.index))?;
        // A value the build knows whole (a closure, a host name, a string) emits nothing: a Static fold.
        match (value, self.b.func.dfg.num_insts() == emitted) {
            (Held::Known, true) => self.provenance.folded += 1,
            _ => self.hand(instruction),
        }
        if let Some(result) = instruction.defined_register() {
            let after = self.after(pc)?;
            let result = usize::from(result);
            if returning {
                return self.ret(value, &after[result]);
            }
            self.write(result, &after[result], value);
        }
        self.jump(pc, pc + 1)
    }

    pub(super) fn read(&mut self, slot: usize, kind: &Val) -> Held {
        super::register_emit::read_slot(self.b, &mut self.vars, slot, kind)
    }

    pub(super) fn write(&mut self, slot: usize, kind: &Val, held: Held) {
        super::register_emit::write_slot(self.b, &mut self.vars, slot, kind, held)
    }
}
