//! One residual function's Cranelift code (`lower`): a block per reached instruction, its
//! registers as variables of the kind each holds there (`kinds`), and on every edge the
//! widening its target's kinds ask for (an int32 that joins a Number).
//!
//! The methods of `Emitter` sit in child modules by domain: control flow (`control`), faults
//! (`faults`), conversions between kinds (`conform`), numeric plans (`numbers`), text (`text`),
//! calls (`calls`, `arguments`) and growing arrays (`arrays`).
use super::builtins;
use super::kinds::{self, Argc, Context, FunctionKinds, RANK_INT32, RANK_NUMBER, Val};
use super::lower::{self, EDGES, Edge, Key, Module, Variables};
use super::ops;
use super::{
    call_emit, field_cache, heap, host, loop_access, loop_copy, loop_version, object_emit, print,
    reals, register_emit,
};
use quench_layers::engine::closed::{self, Absence, ClosedPlans, Rep};
use quench_layers::engine::closed_code::{
    self as code,
    frontend::FunctionBuilder,
    ir::{self, types},
};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{
    ControlFlowLayout, ImmediateRole, Op, Operand, OperandKind, RegisterWindow, WideInstruction,
};
use quench_runtime::staged::meaning;
use quench_runtime::staged::meaning_residual;
use quench_runtime::staged::numeric;
use quench_runtime::staged::sealed;
use quench_runtime::staged::{
    Arguments, Callee, Domain, Invocation, NegativeZero, NumberOperation, Operation, Overflow,
    Receiver,
};
use quench_runtime::tier_surface::Native;

use self::control::{block_leaders, lowering_blocks};

#[path = "emit/arguments.rs"]
mod arguments;
#[path = "emit/arrays.rs"]
mod arrays;
#[path = "emit/calls.rs"]
mod calls;
#[path = "emit/conform.rs"]
mod conform;
#[path = "emit/control.rs"]
mod control;
#[path = "emit/faults.rs"]
mod faults;
#[path = "emit/numbers.rs"]
mod numbers;
#[path = "emit/text.rs"]
mod text;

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
    pub(super) fields: field_cache::FieldCache,
    /// Whether a call was emitted at a pc the field table does not kill at (`note_call`); the function then fails.
    pub(super) call_unkilled: bool,
    pub(super) edges: Vec<Option<ir::FuncRef>>,
    /// What `after` hands `kinds::transfer` to gather, which the lowering drops.
    scratch: std::cell::RefCell<kinds::Out>,
    /// The pc of the instruction being lowered: a call there is protected where a handler's range holds it.
    pub(super) at: usize,
    provenance: Provenance,
    /// The loops emitted twice (`loop_copy`), and the copy whose fast span is being emitted.
    pub(super) copies: Vec<loop_copy::Copy>,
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
        let leaders = block_leaders(module, index, &code);
        let catches = !module
            .program
            .function(bodies.origin(index))
            .handlers
            .is_empty();
        let this_object = matches!(kinds.this, Val::Object(_) | Val::Ref(_));
        let fields = field_cache::FieldCache::of(&code, &kinds.states, this_object, catches);
        let (blocks, copies) = lowering_blocks(b, module, kinds, &leaders);
        Ok(Self {
            module,
            data,
            b,
            index,
            kinds,
            registers: bodies.registers(index),
            vars: variables(module, &code),
            code,
            blocks,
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
        self.prologue()?;
        self.lower_instructions()?;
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

    /// Opens the entry block: the parameters, the variables every forwarded field and the arena mark need, the entry
    /// edges, the environment record, and the jump to the first instruction's block.
    fn prologue(&mut self) -> Result<(), String> {
        let entry = self.b.create_block();
        self.b.append_block_params_for_function_params(entry);
        self.b.switch_to_block(entry);
        self.parameters(entry)?;
        self.define_forwarded_fields();
        if self.index == self.module.analysis.entry {
            self.entry_edges();
        }
        if self.kinds.region {
            self.define_mark();
        }
        self.environment_record()?;
        let first = self.edge_block(None, 0).ok_or("an empty function")?;
        code::jump(self.b, first, &[]);
        Ok(())
    }

    /// Defines every forwarded field's variable on entry, so no path reads it undefined.
    fn define_forwarded_fields(&mut self) {
        for atom in self.fields.atoms().to_vec() {
            let var = self.vars.get(self.b, Key::Field(atom));
            let zero = code::constant(self.b, self.module.pointer, 0);
            self.b.def_var(var, zero);
        }
    }

    /// Defines the arena mark of a region function (`Edge::ArenaMark`), which its release returns to.
    fn define_mark(&mut self) {
        let mark = self.edge_call(Edge::ArenaMark, &[])[0];
        let var = self.vars.get(self.b, Key::Mark);
        self.b.def_var(var, mark);
    }

    /// Lowers each reached instruction in order, entering its block first; a refusal names where it is.
    fn lower_instructions(&mut self) -> Result<(), String> {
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
            (
                self.code[pc],
                Operation::<u64, ()>::of(self.code[pc].split_return().0).as_ref(),
            ),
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

    pub(super) fn instruction(&mut self, pc: usize) -> Result<(), String> {
        self.at = pc;
        self.vars.at = pc;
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
        register_emit::read_slot(self.b, &mut self.vars, slot, kind)
    }

    pub(super) fn write(&mut self, slot: usize, kind: &Val, held: Held) {
        register_emit::write_slot(self.b, &mut self.vars, slot, kind, held)
    }

    /// An operand's code and kind: a register's variable, or a constant.
    pub(super) fn operand(
        &mut self,
        state: &[Val],
        operand: Operand,
    ) -> Result<(Held, Val), String> {
        let cx = self.context();
        let kind = kinds::operand(&cx, state, operand)?;
        if operand.kind() == Some(OperandKind::Register) {
            let register = usize::from(
                operand
                    .register_index()
                    .ok_or("a register operand without its register")?,
            );
            return Ok((self.read(register, &kind), kind));
        }
        let number = ops::constant_number(&cx, operand);
        Ok((
            match (&kind, number) {
                (kind, Some(number)) if kind.held_rank() == Some(RANK_INT32) => Held::Number(
                    code::constant(self.b, types::I32, i64::from(number as i32)),
                    RANK_INT32,
                ),
                (Val::Number | Val::Real(..), Some(number)) => {
                    Held::Number(code::number(self.b, number), RANK_NUMBER)
                }
                (Val::Null, _) => self.null(),
                _ => Held::Known,
            },
            kind,
        ))
    }
    /// The value a non-call instruction defines.
    fn value(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        Ok(match instruction.op() {
            // A Number row its kinds did not plan (an update of a non-number) has no hand form.
            _ if Operation::<u64, ()>::number_of(instruction).is_some() => {
                return Err("a Number row of no numbers".into());
            }
            _ if meaning_residual::is_arguments_length_opcode(instruction) => {
                let Argc::Count(count) = self.kinds.argc else {
                    return Err("an arguments length of a function no single count reaches".into());
                };
                Held::Number(code::constant(self.b, types::I32, count as i64), RANK_INT32)
            }
            _ if meaning_residual::is_argument_get_opcode(instruction) => {
                self.argument_get(state, instruction)?
            }
            _ => Held::Known,
        })
    }
}

/// The variables of a function's frame: its growing arrays' sites, and the loops whose headers it reloads (`loop_access`).
fn variables(module: &Module<'_>, code: &[WideInstruction]) -> Variables {
    let grown = module
        .analysis
        .facts
        .grown
        .iter()
        .map(|(site, _)| *site)
        .collect();
    Variables::new(module.pointer, grown, loop_access::loops(code))
}

/// The scratch a transfer gathers into: the analysis's facts, and no calls yet.
fn scratch(module: &Module<'_>) -> std::cell::RefCell<kinds::Out> {
    std::cell::RefCell::new(kinds::Out {
        calls: Vec::new(),
        facts: module.analysis.facts.clone(),
    })
}

/// Whether `kind` is `undefined` or `null` alone, which an `Optional` holds as its absent word
/// (`closed_code::ABSENT_INT32`), a `NumberOptional` as NaN.
pub(super) fn absent(kind: &Val) -> bool {
    matches!(kind, Val::Undefined | Val::Null | Val::Nullish(None))
}
