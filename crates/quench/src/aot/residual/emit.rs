//! One residual function's Cranelift code (`lower`): a block per reached instruction, its
//! registers as variables of the kind each holds there (`kinds`), and on every edge the
//! widening its target's kinds ask for (an int32 that joins a Number).
use super::builtins;
use super::kinds::{
    self, Argc, Context, FunctionKinds, Val, RANK_INT32, RANK_NUMBER, RANK_OPTIONAL,
};
use super::lower::{Edge, Key, Module, Variables, EDGES};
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
    Arguments, Callee, Domain, Invocation, NegativeZero, NumberOperation, Operation, Overflow,
    Receiver,
};
use quench_runtime::tier_surface::Native;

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
    /// How many reached instructions enter each pc (`register_emit::entries`).
    pub(super) entries: Vec<u32>,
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
    /// The function's block a row's failed check restarts the run from (`trap_block`), once made.
    pub(super) trap_block: Option<ir::Block>,
    /// The pcs of the program's entry that may run more than once (inside a loop), where it is the function emitted:
    /// any other pc of it runs once per program (`object_emit::arena_object`). `None` for every other function.
    pub(super) repeated: Option<quench_runtime::bitset::BitSet>,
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
        let mut leaders = leaders(&code);
        let catches = !module
            .program
            .function(bodies.origin(index))
            .handlers
            .is_empty();
        let this_object = matches!(kinds.this, Val::Object(_) | Val::Ref(_));
        let fields = super::field_cache::FieldCache::of(&code, &kinds.states, this_object, catches);
        // A handler starts a block: the landing of each call its range protects jumps there.
        for handler in &module.program.function(bodies.origin(index)).handlers {
            if let Some(leader) = leaders.get_mut(handler.target as usize) {
                *leader = true;
            }
        }
        let blocks: Vec<Option<ir::Block>> = leaders
            .iter()
            .enumerate()
            .map(|(pc, leader)| (kinds.states.reached(pc) && *leader).then(|| b.create_block()))
            .collect();
        let copies = super::loop_copy::build(b, &blocks, super::loop_version::plan(module, kinds));
        let loops = super::loop_access::innermost_loops(&code);
        let repeated = (index == module.analysis.entry).then(|| super::loop_access::in_loops(&code));
        Ok(Self {
            module,
            data,
            b,
            index,
            kinds,
            entries: super::register_emit::entries(&code, &kinds.states),
            code,
            registers: bodies.registers(index),
            blocks,
            vars: Variables::new(
                module.pointer,
                module
                    .analysis
                    .facts
                    .grown
                    .iter()
                    .map(|(site, _)| *site)
                    .collect(),
                loops,
            ),
            fields,
            call_unkilled: false,
            edges: vec![None; EDGES.len()],
            scratch: std::cell::RefCell::new(kinds::Out {
                calls: Vec::new(),
                facts: module.analysis.facts.clone(),
            }),
            provenance: Provenance::default(),
            at: 0,
            skipped: None,
            copies,
            active: None,
            trap_block: None,
            repeated,
        })
    }

    /// Emits the function and finishes its builder: where its instructions came from.
    pub(super) fn run(mut self) -> Result<Provenance, String> {
        let entry = self.b.create_block();
        self.b.append_block_params_for_function_params(entry);
        self.b.switch_to_block(entry);
        self.parameters(entry)?;
        // Every forwarded field's variable is defined on entry, so no path reads it undefined.
        for atom in self.fields.atoms().to_vec() {
            let var = self.vars.get(self.b, Key::Field(atom));
            let zero = code::constant(self.b, self.module.pointer, 0);
            self.b.def_var(var, zero);
        }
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
        for pc in 0..self.code.len() {
            if !self.kinds.states.reached(pc) || self.skipped == Some(pc) {
                continue;
            }
            if let Some(block) = self.blocks[pc] {
                self.enter_block(block, pc);
            }
            // A refusal names where it is, unless the row that refused named it already.
            self.instruction(pc)
                .map_err(|refusal| match refusal.contains(" pc ") {
                    true => refusal,
                    false => format!("{refusal} ({})", self.site(pc)),
                })?;
        }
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

    pub(super) fn state(&self, pc: usize) -> Result<Vec<Val>, String> {
        self.kinds
            .states
            .get(pc)
            .map(std::borrow::Cow::into_owned)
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

    /// Where a refusal at `pc` is: the function's index and its origin's name, then `pc`.
    pub(super) fn site(&self, pc: usize) -> String {
        let program = self.module.program;
        let origin = self.module.analysis.bodies.origin(self.index);
        let name = program
            .function(origin)
            .name
            .and_then(|atom| program.atoms.get(atom as usize))
            .map_or("<anonymous>", |name| name.as_ref());
        format!("function {} {name} pc {pc}", self.index)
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
        let mut state = self.state(pc)?;
        let (instruction, returning) = self.code[pc].split_return();
        if self.module.analysis.facts.restarts {
            self.present_operands(&mut state, instruction);
        }
        if let Some(handler) = self.handler(pc) {
            self.own_fault(pc, &state, instruction, handler)?;
        }
        if let Some(only) = self.decided(pc, instruction) {
            self.provenance.folded += 1;
            return self.jump(pc, only);
        }
        if ops::traps(&self.context(), &state, instruction) {
            self.trap();
            self.hand(instruction);
            return Ok(());
        }
        if self.kind_jump(pc, &state, instruction)? {
            self.hand(instruction);
            return Ok(());
        }
        self.assume(&mut state, instruction)?;
        if self.tested(pc, &state, (instruction, returning))? {
            return Ok(());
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
            .map_err(|reason| format!("{reason} ({})", self.site(pc)))?;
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

    /// A jump on a comparison the kinds of its operands answer by a value test rather than a row: an equality of two
    /// strings (`ops::string_equality`), their string values compared by the support's row; a loose test of an
    /// int32-or-absent value against `null` (`ops::absence_test`), whether its word holds an int32. The jump is taken
    /// where the comparison is false. Whether the instruction was one.
    fn kind_jump(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        if !meaning::is_jump_binary_false(instruction) {
            return Ok(false);
        }
        let operator = instruction.binary_operator_field();
        let (left, left_kind) = self.operand(state, instruction.operand_b())?;
        let (right, right_kind) = self.operand(state, instruction.operand_c())?;
        let operands = ((left, &left_kind), (right, &right_kind));
        let Some((asked, answer)) = self.value_test(operator, operands)? else {
            return Ok(false);
        };
        let (on, taken) = (self.b.create_block(), self.b.create_block());
        code::branch_on_answer(self.b, asked, answer, on, taken);
        self.b.switch_to_block(taken);
        self.jump(pc, instruction.jump_target() as usize)?;
        self.b.switch_to_block(on);
        self.jump(pc, pc + 1)?;
        Ok(true)
    }

    /// Returns `held`, of kind `kind`, from the function: `main` returns the exit status 0.
    pub(super) fn ret(&mut self, held: Held, kind: &Val) -> Result<(), String> {
        // A value no solve reached (a call whose callee only restarts): the return is never taken.
        if *kind == Val::Unset {
            self.trap();
            return Ok(());
        }
        let returns = self.kinds.returns.clone();
        let held = self.conform(held, kind, &returns)?;
        if self.kinds.region {
            let var = self.vars.get(self.b, Key::Mark);
            let mark = self.b.use_var(var);
            self.edge_call(Edge::ArenaRelease, &[mark]);
        }
        if self.index == self.module.analysis.entry {
            let status = code::constant(self.b, types::I32, 0);
            code::ret(self.b, &[status]);
            return Ok(());
        }
        let value = match (self.kinds.returns.held_rank(), held) {
            (Some(rank), Held::Number(value, from)) => Some(self.widen(value, from, rank)),
            (Some(_), _) => return Err("a numeric return of a non-number".into()),
            (None, Held::Boolean(value)) => Some(value),
            (None, Held::Pointer(value)) if self.kinds.returns.is_pointer() => Some(value),
            (None, Held::Bytes(bytes, length)) if self.kinds.returns.held_pair() => {
                code::ret(self.b, &[bytes, length]);
                return Ok(());
            }
            (None, _) => None,
        };
        code::ret(self.b, &value.into_iter().collect::<Vec<_>>());
        Ok(())
    }

    /// Goes from the instruction at `from` to `to`, widening what `to`'s kinds widen.
    pub(super) fn jump(&mut self, from: usize, to: usize) -> Result<(), String> {
        // A field read of `null` or `undefined` faults at its load and raises there (`ops::faults`): control never
        // leaves it, and the solve reached nothing past it.
        if !self.kinds.states.reached(to) && ops::faults(&self.state(from)?, self.code[from]) {
            code::unreachable(self.b);
            return Ok(());
        }
        let after = self.after(from)?;
        // The kinds the edge leaves, as the analysis narrowed them where it joined them into `to` (`heap::narrowed`:
        // a maybe-null object is `null` on its falsy edge).
        let cx = self.context();
        let edge = super::heap::narrowed(&cx, &after, (from, self.code[from]), to != from + 1)
            .map(std::borrow::Cow::into_owned);
        if let Some(edge) = &edge {
            self.narrow_words(&after, edge);
        }
        self.enter(edge.as_deref().unwrap_or(&after), Some(from), to)
    }

    /// Holds each frame slot an edge narrowed from an int32-or-absent value to its int32 (`heap::null_narrowed`) as
    /// that int32, which the edge's readers take.
    fn narrow_words(&mut self, after: &[Val], edge: &[Val]) {
        let frame = self.frame_slots();
        for (slot, (have, narrowed)) in after.iter().zip(edge).enumerate().take(frame) {
            if let (Val::Dynamic(..), Val::Str) = (have, narrowed) {
                self.unboxed_string(slot, have);
                continue;
            }
            if !matches!((have, narrowed), (Val::Optional(..), Val::Int(_))) {
                continue;
            }
            if let Held::Number(word, RANK_OPTIONAL) = self.read(slot, have) {
                let int32 = code::count(self.b, word);
                self.write(slot, narrowed, Held::Number(int32, RANK_INT32));
            }
        }
    }

    /// The frame's registers and locals; the analysis's own entries past them (`heap::capture_home`) hold no word.
    fn frame_slots(&self) -> usize {
        let origin = self.module.analysis.bodies.origin(self.index);
        self.registers + usize::from(self.module.program.function(origin).locals)
    }

    /// Goes from `from` (`None` at the entry) to the instruction at `to` with the kinds `after`, widening what `to`'s kinds
    /// widen. A leader is entered through its block (`edge_block`); any other instruction goes on in the current one.
    fn enter(&mut self, after: &[Val], from: Option<usize>, to: usize) -> Result<(), String> {
        let block = self.edge_block(from, to);
        self.convert(after, to)?;
        self.exit_steps(from, to)?;
        if self.vars.enters_loop(from, to) {
            self.load_headers(to);
        }
        if let Some(block) = block {
            code::jump(self.b, block, &[]);
        }
        Ok(())
    }

    /// Writes the registers and locals of `after` as the kinds the instruction at `to` holds them (`enter` without the
    /// jump), so a conditional at `to` may be emitted in place.
    pub(super) fn convert(&mut self, after: &[Val], to: usize) -> Result<(), String> {
        let target = self
            .kinds
            .states
            .get(to)
            .map(std::borrow::Cow::into_owned)
            .ok_or_else(|| {
                format!(
                    "a jump to the unreached instruction {to} of function {}",
                    self.index
                )
            })?;
        let frame = self.frame_slots();
        for (slot, (have, want)) in after.iter().zip(&target).enumerate().take(frame) {
            if conformed(have, want) {
                let held = self.read(slot, have);
                let held = self.conform(held, have, want)?;
                self.write(slot, want, held);
                continue;
            }
            let (Some(have_rank), Some(want_rank)) = (have.held_rank(), want.held_rank()) else {
                continue;
            };
            if have_rank == want_rank {
                continue;
            }
            if let Held::Number(value, _) = self.read(slot, have) {
                let value = self.widen(value, have_rank, want_rank);
                self.write(slot, want, Held::Number(value, want_rank));
            }
        }
        Ok(())
    }

    /// The handler that protects the instruction at `pc`, if one does (`kinds::handler`).
    pub(super) fn handler(&self, pc: usize) -> Option<quench_runtime::bytecode::Handler> {
        let function = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index));
        kinds::handler(function, pc).copied()
    }

    /// Goes to `handler` from the instruction at `pc`, which raised the error record `error`: the kinds before the
    /// instruction, the handler's slot holding the error.
    pub(super) fn catch(
        &mut self,
        pc: usize,
        handler: quench_runtime::bytecode::Handler,
        error: ir::Value,
    ) -> Result<(), String> {
        let mut caught = self.state(pc)?;
        let slot = match handler.slot {
            Some(quench_runtime::bytecode::ThrownValueSlot::Register(register)) => {
                Some(usize::from(register))
            }
            Some(quench_runtime::bytecode::ThrownValueSlot::Local(local)) => {
                Some(self.registers + usize::from(local))
            }
            None => None,
        };
        if let Some(slot) = slot {
            *caught
                .get_mut(slot)
                .ok_or("a thrown value past the frame")? = Val::Failure;
            self.write(slot, &Val::Failure, Held::Pointer(error));
        }
        // A function that shares its locals keeps them in its record, where its local rows read them (`slot_plan`).
        if let Some(quench_runtime::bytecode::ThrownValueSlot::Local(local)) = handler.slot {
            let facts = &self.module.analysis.facts;
            if facts.is_boxed(self.index) {
                let kind = facts
                    .env
                    .get(self.index as usize)
                    .and_then(|locals| locals.get(usize::from(local)))
                    .cloned()
                    .unwrap_or(Val::Unset);
                if !kind.whole() {
                    let place = super::object_emit::place(
                        (1 + usize::from(local)) * super::heap::FIELD_BYTES,
                        &kind,
                    )?;
                    let record = self.record_of(self.index);
                    quench_layers::engine::closed::field_write(self.b, record, place, error);
                }
            }
        }
        self.enter(&caught, Some(pc), handler.target as usize)
    }

    /// The null object a field read or write at `pc` faults on, where its own function catches: the unwinder passes
    /// this frame for a fault (`unwind::from_fault`), so the object is tested and a `null` or `undefined` one goes to
    /// `handler` with the TypeError the signal edge would throw (`unwind::NULL_READ`).
    fn own_fault(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        handler: quench_runtime::bytecode::Handler,
    ) -> Result<(), String> {
        let (slot, kind) = match kinds::faulting_object(&self.context(), state, instruction) {
            None => return Ok(()),
            Some((Some(slot), kind)) => (slot, kind),
            Some((None, _)) => {
                return Err(
                    "a field of a `this` that may be null, where its function catches".into(),
                );
            }
        };
        let Held::Pointer(object) = self.read(slot, &kind) else {
            return Err(format!("a field of {kind:?} that holds no pointer"));
        };
        let (present, absent) = (self.b.create_block(), self.b.create_block());
        code::branch_on_nullish(self.b, object, present, absent);
        self.b.set_cold_block(absent);
        self.b.switch_to_block(absent);
        // The engine's message (`object_get::species_diagnostics`, `object_assignment`): the object's `null` or
        // `undefined` by its word, and the field's name.
        let (verb, gerund, atom) = match super::heap::field_lookup_if_role(instruction) {
            Some(quench_runtime::bytecode::FieldLookup::Atom { atom, .. }) => {
                ("read", "reading", atom)
            }
            _ => ("set", "setting", instruction.atom_index()),
        };
        let name = self
            .module
            .program
            .atoms
            .get(atom as usize)
            .unwrap_or_default();
        let [null, undefined] = ["null", "undefined"].map(|kind| {
            format!("Cannot {verb} properties of {kind} ({gerund} '{name}')").into_bytes()
        });
        let pointer = self.module.pointer;
        let lengths = [null.len(), undefined.len()]
            .map(|length| code::constant(self.b, pointer, length as i64));
        let messages = [null, undefined].map(|message| self.data.address(self.b, message, pointer));
        let bytes = code::chosen(self.b, object, &messages);
        let length = code::chosen(self.b, object, &lengths);
        let record = self.error_record(pc, super::host::unwind::TYPE_ERROR, bytes, length);
        self.catch(pc, handler, record)?;
        self.b.switch_to_block(present);
        Ok(())
    }

    /// Throws what `register` holds at `pc` (`throw`).
    pub(super) fn raise(&mut self, pc: usize, state: &[Val], register: u16) -> Result<(), String> {
        let kind = kinds::register(state, register)?;
        let Held::Pointer(error) = self.read(usize::from(register), &kind) else {
            return Err(format!("a throw of {kind:?}"));
        };
        self.throw(pc, error)
    }

    /// Throws the error record `error` at `pc`: to the handler that protects it in this function, else through the throw
    /// edge, which resumes at a caller's handler (`unwind::quench_throw`) and never returns here.
    pub(super) fn throw(&mut self, pc: usize, error: ir::Value) -> Result<(), String> {
        if let Some(handler) = self.handler(pc) {
            return self.catch(pc, handler, error);
        }
        // A throw leaves the function: its block is out of the hot path's line.
        let block = self.b.current_block().ok_or("a throw outside a block")?;
        self.b.set_cold_block(block);
        self.edge_call(Edge::Throw, &[error]);
        code::unreachable(self.b);
        Ok(())
    }

    /// A comparison jump: to its target where the comparison fails, else on.
    /// The one successor a two-way jump at `pc` has where the analysis reaches only it: its test is decided by
    /// what the build knows (a Static input), so it folds to a jump and its operands are not read (Jones: no
    /// residual row computes what the static input determines).
    pub(super) fn decided(&self, pc: usize, instruction: WideInstruction) -> Option<usize> {
        // A guard of a value proved present never fails: it folds to nothing (`kinds::transfer` declines any other).
        if meaning::is_require_object_coercible(instruction) {
            let operand = self
                .kinds
                .states
                .slot(pc, usize::from(instruction.register_b()));
            return operand
                .filter(|kind| super::kinds::present(kind))
                .map(|_| pc + 1);
        }
        if instruction.op().control_flow_layout() != ControlFlowLayout::ConditionalJump {
            return None;
        }
        // A comparison the kinds decide takes the edge it names: the jump is taken where it is false. Reachability
        // cannot tell, since a target the body also reaches is reached whichever edge the comparison takes.
        if meaning::is_jump_binary_false(instruction) {
            if let Some(holds) = self.decided_comparison(pc, instruction) {
                return Some(if holds {
                    pc + 1
                } else {
                    instruction.jump_target() as usize
                });
            }
        }
        let reached = |to: usize| self.kinds.states.reached(to);
        let (on, taken) = (pc + 1, instruction.jump_target() as usize);
        match (reached(on), reached(taken)) {
            (true, false) => Some(on),
            (false, true) => Some(taken),
            _ => None,
        }
    }

    /// `held`, of kind `have`, as kind `want` holds it: a closure or `null` that a closure set joins is the set's
    /// word, its record address (0 for none) tagged with its function's (`Val::Closures`); any other as it is.
    pub(super) fn conform(&mut self, held: Held, have: &Val, want: &Val) -> Result<Held, String> {
        // A value joined into a dynamic word is boxed (`dynamic`).
        if matches!(want, Val::Dynamic(..)) && !matches!(have, Val::Dynamic(..)) {
            return self.boxed(held, have).map(Held::Pointer);
        }
        if let Some(absent) = self.conform_absent(held, have, want) {
            return Ok(absent);
        }
        // A boolean the build knows, joined with others, is its byte.
        if let (Val::Bool(value), Val::Boolean) = (have, want) {
            return Ok(Held::Boolean(code::constant(
                self.b,
                types::I8,
                i64::from(*value),
            )));
        }
        // A string joined with others is its string value.
        if want.string_value() && have.string() {
            return super::print::string(self, held, have).map(Held::Pointer);
        }
        if !matches!(want, Val::Closures(..)) {
            return Ok(held);
        }
        self.conform_closures(held, have)
    }

    /// `undefined` or `null` as a kind that holds it absent: `undefined` an object kind joins is its word
    /// (`register_emit::UNDEFINED_WORD`, `Val::Nullish`); one an int32 kind joins is its absent word (`Val::Optional`),
    /// a Number kind's NaN. `None` for any other value.
    fn conform_absent(&mut self, held: Held, have: &Val, want: &Val) -> Option<Held> {
        if *have == Val::Undefined && want.holds_undefined() {
            let word = super::register_emit::UNDEFINED_WORD;
            return Some(Held::Pointer(code::constant(
                self.b,
                self.module.pointer,
                word,
            )));
        }
        match want {
            Val::Optional(..) if absent(have) => Some(Held::Number(
                self.absent_optional(held, have),
                RANK_OPTIONAL,
            )),
            Val::NumberOptional(_) if absent(have) => {
                Some(Held::Number(self.absent_number(held, have), RANK_NUMBER))
            }
            // `undefined`, like `null`, is a closure set's absent member, its word 0: a set that may be absent is
            // called only where a test has cleared it (`Val::closures`), and a strict equality declines
            // (`heap::pointer_comparison`).
            Val::Closures(_, true) if *have == Val::Undefined => Some(Held::Pointer(
                code::constant(self.b, self.module.pointer, 0),
            )),
            _ => None,
        }
    }

    /// `held`, of kind `have`, as a closure set holds it: its record address tagged with its function's, or the set's
    /// word where `have` is a set already (`Val::Closures`).
    fn conform_closures(&mut self, held: Held, have: &Val) -> Result<Held, String> {
        let pointer = self.module.pointer;
        Ok(match (have, held) {
            (Val::Closures(..) | Val::Nullish(None), held) => held,
            (Val::Null | Val::Unset, _) => Held::Pointer(code::constant(self.b, pointer, 0)),
            (Val::Closure(function), _) => {
                let tag = self.module.analysis.closure_tag(*function)?;
                Held::Pointer(code::constant(self.b, pointer, tag))
            }
            (Val::Bound(function), Held::Pointer(record)) => {
                let tag = self.module.analysis.closure_tag(*function)?;
                Held::Pointer(code::tagged(self.b, record, tag))
            }
            (have, _) => return Err(format!("{have:?} held as a closure set")),
        })
    }

    /// `value` of rank `from` as rank `to` (never narrower).
    pub(super) fn widen(&mut self, value: ir::Value, from: u8, to: u8) -> ir::Value {
        super::register_emit::widen(self.b, value, from, to)
    }

    /// Notes a call the emitter makes at the instruction being emitted: the field table must kill at it.
    pub(super) fn note_call(&mut self) {
        // An allocation (a closure, an array, an object literal) runs no guest code and writes only what it makes.
        let allocates =
            quench_runtime::staged::Allocation::decode(self.code[self.at], &[]).is_some();
        if !allocates && !self.fields.kills_at(self.at) {
            self.call_unkilled = true;
        }
    }

    /// Reloads the headers of the growing arrays the instruction at `self.at` finds in registers, after a call that may
    /// have grown them (`register_emit::reload_headers`).
    pub(super) fn reload_headers(&mut self) {
        self.reload_headers_at(self.at);
    }

    /// Continues at `block`, the leader of the instruction at `pc`. A handler's block is entered only by a throwing
    /// call, which may have grown the arrays a register holds, so it reloads their headers (`reload_headers_at`).
    pub(super) fn enter_block(&mut self, block: ir::Block, pc: usize) {
        self.b.switch_to_block(block);
        let handler = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index))
            .handlers
            .iter()
            .any(|handler| handler.target as usize == pc);
        if handler {
            self.reload_headers_at(pc);
        }
    }

    /// `reload_headers` for the instruction at `pc`: a handler's block reloads where its throwing calls may have grown.
    pub(super) fn reload_headers_at(&mut self, pc: usize) {
        if self.vars.looped(pc) {
            self.load_headers(pc);
        }
    }

    /// Defines the header variables of the growing arrays the instruction at `pc` finds in registers.
    fn load_headers(&mut self, pc: usize) {
        let kinds = self.kinds;
        if let Some(state) = kinds.states.get(pc) {
            super::register_emit::reload_headers(self.b, &mut self.vars, &state);
        }
    }

    /// The length word of the growing array in frame slot `slot`, from its header.
    pub(super) fn grown_length(&mut self, slot: usize) -> ir::Value {
        super::register_emit::grown_length_of(self.b, &mut self.vars, slot)
    }

    /// The values pointer of the growing array in frame slot `slot`, from its header.
    pub(super) fn grown_values(&mut self, slot: usize) -> ir::Value {
        super::register_emit::grown_values_of(self.b, &mut self.vars, slot)
    }

    pub(super) fn read(&mut self, slot: usize, kind: &Val) -> Held {
        super::register_emit::read_slot(self.b, &mut self.vars, slot, kind)
    }

    pub(super) fn write(&mut self, slot: usize, kind: &Val, held: Held) {
        super::register_emit::write_slot(self.b, &mut self.vars, slot, kind, held)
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

    /// `f.apply(t, arguments)` (`ops::forwarding_call`): `f`'s call with `t`, the window's first register, as `this`
    /// and the function's own arguments, its saved parameters at its count.
    fn forwarded(
        &mut self,
        pc: usize,
        state: &[Val],
        function: u32,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let function = self.module.analysis.bodies.callee(self.index, pc, function);
        let Some(count) = self
            .kinds
            .forwarded_count(&self.module.analysis.bodies, function)
        else {
            return Err("a forwarding call of a function no single count reaches".into());
        };
        let this = self.receiver_word(state, window.base);
        self.call_passing(
            state,
            function,
            (None, this),
            super::call_emit::Passed::Forwarded(count),
        )
    }

    /// `arguments[index]` where the kinds bound the index within the count: the table of the parameters the entry saved
    /// (`save_argument`), selected by the index (`code::chosen`). The parameters share one held shape.
    fn argument_get(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Held, String> {
        let Argc::Count(count) = self.kinds.argc else {
            return Err("an argument read of a function no single count reaches".into());
        };
        // An index the analysis holds as one int (an unrolled loop's counter): the argument it names, read directly.
        if let Some(slot) =
            static_index(state, instruction.operand_b()).filter(|slot| *slot < count)
        {
            return self.argument_held(slot);
        }
        let (Held::Number(index, RANK_INT32), _) = self.operand(state, instruction.operand_b())?
        else {
            return Err("an argument index that is no int32".into());
        };
        let helds = (0..count)
            .map(|slot| self.argument_held(slot))
            .collect::<Result<Vec<_>, _>>()?;
        self.chosen_argument(index, helds)
    }

    /// `arguments[index]` of the parameters `helds`: the one the index selects among words of one shape, else among
    /// their dynamic words (`boxed_argument`).
    fn chosen_argument(&mut self, index: ir::Value, helds: Vec<Held>) -> Result<Held, String> {
        let shape = helds
            .first()
            .copied()
            .ok_or("an argument read of a function with no arguments")?;
        let Some(table) = helds
            .iter()
            .map(|held| same_shape(shape, *held))
            .collect::<Option<Vec<ir::Value>>>()
        else {
            return self.boxed_argument(index, helds);
        };
        let chosen = code::chosen(self.b, index, &table);
        match shape {
            Held::Number(_, rank) => Ok(Held::Number(chosen, rank)),
            Held::Pointer(_) => Ok(Held::Pointer(chosen)),
            _ => Err("an argument read of no word".into()),
        }
    }

    /// The saved parameter at positional argument `slot`, as its held value.
    /// `arguments[index]` of parameters held in different shapes (`helds`), which the read's kind joins into a dynamic
    /// word: each boxed (`Emitter::boxed`), the word selected by the index.
    fn boxed_argument(&mut self, index: ir::Value, helds: Vec<Held>) -> Result<Held, String> {
        let kinds = self.kinds.params.clone();
        let table = helds
            .into_iter()
            .zip(kinds.iter())
            .map(|(held, kind)| self.boxed(held, kind))
            .collect::<Result<Vec<ir::Value>, String>>()?;
        Ok(Held::Pointer(code::chosen(self.b, index, &table)))
    }

    pub(super) fn argument_held(&mut self, slot: usize) -> Result<Held, String> {
        let kind = self
            .kinds
            .params
            .get(slot)
            .ok_or("an argument past the parameters")?;
        // A text constant is known to its kind, as a text load is (`operand`'s `Held::Known`).
        if matches!(kind, Val::Text(_)) {
            return Ok(Held::Known);
        }
        if kind.held_pair() && kind.held_rank().is_none() && !kind.is_pointer() {
            let bytes = self.vars.get(self.b, Key::ArgumentBytes(slot));
            let length = self.vars.get(self.b, Key::ArgumentLength(slot));
            return Ok(Held::Bytes(self.b.use_var(bytes), self.b.use_var(length)));
        }
        let (key, rank) = match (kind.held_rank(), kind.is_pointer()) {
            (Some(rank), _) => (Key::Argument(slot, rank), Some(rank)),
            (None, true) => (Key::Argument(slot, super::lower::POINTER_ELEMENT), None),
            _ => return Err("an argument of no word".into()),
        };
        let var = self.vars.get(self.b, key);
        let value = self.b.use_var(var);
        Ok(match rank {
            Some(rank) => Held::Number(value, rank),
            None => Held::Pointer(value),
        })
    }

    /// The Number row a value instruction decodes to (`Operation::decode`: `++`/`--`, `+x`, `-x`) as the kinds
    /// at `pc` specialize it (rule 1): its domain is its result's rank (`ops::inc_dec`, `ops::unary` define
    /// it), so an update that stays int32 cannot overflow and one whose result is binary64 steps binary64.
    pub(super) fn value_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if let Some(part) = self.part_plan(state, instruction)? {
            return Ok(part);
        }
        // `!x` the build does not know: the truthiness row over the operand's byte or word (`ops::unary`).
        if instruction.op().immediate_role() == ImmediateRole::UnaryOperator
            && instruction.unary_operator() == oxc_ast::ast::UnaryOperator::LogicalNot as u32
            && self
                .after(pc)?
                .get(usize::from(instruction.result_register()))
                == Some(&Val::Boolean)
        {
            return Ok(ClosedPlans {
                generic: true,
                ..ClosedPlans::default()
            });
        }
        let Some(decoded) = Operation::<u64, ()>::number_of(instruction) else {
            return Ok(ClosedPlans::default());
        };
        // `+` of a host string (an argument) is the host's conversion at the edge, the row's general arm.
        if let (
            Val::Argument,
            NumberOperation::Unary(quench_runtime::staged::numeric::UnaryOperation {
                destination,
                source,
                operation,
                ..
            }),
        ) = (kinds::register(state, instruction.register_b())?, decoded)
        {
            let Held::Bytes(bytes, length) =
                self.read(usize::from(instruction.register_b()), &Val::Argument)
            else {
                return Err("an argument without its bytes".into());
            };
            let number = self.edge_call(Edge::StringNumber, &[bytes, length])[0];
            // The int32 domain's row reaches the general arm past its binary64 one (`float` declines the int32 read).
            return Ok(ClosedPlans {
                number: Some(NumberOperation::Unary(
                    quench_runtime::staged::numeric::UnaryOperation {
                        destination,
                        source,
                        operation,
                        domain: Domain::Int32,
                    },
                )),
                float: true,
                host: Some((number, Rep::Float64)),
                ..ClosedPlans::default()
            });
        }
        let source = kinds::register(state, instruction.register_b())?.held_rank();
        let result = self
            .after(pc)?
            .get(usize::from(instruction.result_register()))
            .and_then(Val::rank);
        let (Some(source), Some(result)) = (source, result) else {
            return Ok(ClosedPlans::default());
        };
        let int = source == RANK_INT32 && result == RANK_INT32;
        let domain = if int { Domain::Int32 } else { Domain::Float64 };
        let number = match decoded {
            NumberOperation::IncDec(quench_runtime::staged::numeric::IncDecOperation {
                destination,
                source,
                decrement,
                ..
            }) => NumberOperation::IncDec(quench_runtime::staged::numeric::IncDecOperation {
                destination,
                source,
                decrement,
                // An int32 step its operand's range does not keep inside int32 is checked (`ops::inc_dec`).
                overflow: match ops::update_overflows(
                    &kinds::register(state, instruction.register_b())?,
                    decrement,
                ) && match decrement {
                    true => !self.counter_decrement_held(instruction.register_b()),
                    false => !self.steps_covered_key(self.at, instruction.register_b()),
                } {
                    true => Overflow::Exit,
                    false => Overflow::Impossible,
                },
            }),
            NumberOperation::Unary(quench_runtime::staged::numeric::UnaryOperation {
                destination,
                source,
                operation,
                ..
            }) => NumberOperation::Unary(quench_runtime::staged::numeric::UnaryOperation {
                destination,
                source,
                operation,
                domain,
            }),
            // `~` of an int32 (`ops::unary` defines no other) is the row as decoded.
            NumberOperation::BitwiseNot(quench_runtime::staged::numeric::BitwiseNotOperation {
                ..
            }) if int => decoded,
            // ToNumeric of a number (a postfix update's old value) is the number, as decoded.
            NumberOperation::ToNumeric(quench_runtime::staged::numeric::ToNumericOperation {
                ..
            }) => decoded,
            _ => return Ok(ClosedPlans::default()),
        };
        Ok(ClosedPlans {
            number: Some(number),
            float: !int,
            ..ClosedPlans::default()
        })
    }

    /// The answer of the comparison a jump at `pc` makes, where its operands' kinds decide it (`ops::decided_comparison`).
    fn decided_comparison(&self, pc: usize, instruction: WideInstruction) -> Option<bool> {
        let cx = self.context();
        let state = &*self.kinds.states.get(pc)?;
        let left = kinds::operand(&cx, state, instruction.operand_b()).ok()?;
        let right = kinds::operand(&cx, state, instruction.operand_c()).ok()?;
        ops::decided(cx.facts, instruction.binary_operator_field(), &left, &right)
    }

    /// How the operator at `instruction` reads an operand that may be absent (`ops::absence`).
    pub(super) fn absence(&self, state: &[Val], instruction: WideInstruction) -> Absence {
        let cx = self.context();
        let kind = |operand| kinds::operand(&cx, state, operand).unwrap_or(Val::Unset);
        ops::absence(
            instruction,
            [
                &kind(instruction.operand_b()),
                &kind(instruction.operand_c()),
            ],
        )
    }

    /// Whether a binary operator compares two values its kinds hold as numbers or addresses (`ops::comparison`).
    pub(super) fn compares(&self, state: &[Val], instruction: WideInstruction) -> bool {
        let cx = self.context();
        let (Ok(left), Ok(right)) = (
            kinds::operand(&cx, state, instruction.operand_b()),
            kinds::operand(&cx, state, instruction.operand_c()),
        ) else {
            return false;
        };
        left != Val::Unset
            && right != Val::Unset
            && ops::compared_rank(instruction.binary_operator(), &left, &right).is_some()
    }

    /// The plan of a `+` whose value is a concatenation the build holds as Static pieces (`Val::Concat`): each
    /// operand's value captured as its piece, and the row's general arm defining the Static value.
    pub(super) fn concat_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<ClosedPlans>, String> {
        let Some(result) = instruction.defined_register() else {
            return Ok(None);
        };
        if !matches!(
            self.after(pc)?.get(usize::from(result)),
            Some(Val::Concat(_))
        ) {
            return Ok(None);
        }
        for (side, operand) in [
            (0u8, instruction.operand_b()),
            (1u8, instruction.operand_c()),
        ] {
            let (held, kind) = self.operand(state, operand)?;
            self.capture(pc as u32, side, held, &kind);
        }
        let placeholder = code::constant(self.b, self.module.pointer, 0);
        Ok(Some(ClosedPlans {
            number: Operation::<u64, ()>::number_of(instruction),
            float: true,
            host: Some((placeholder, Rep::Static)),
            ..ClosedPlans::default()
        }))
    }

    /// The plan of a binary64 `%` (`ops::number`'s `Remainder` in `Domain::Float64`): the edge row's remainder of
    /// its operands' binary64s, as the row's general arm, which its declined int32 reads (`float`) reach.
    pub(super) fn remainder_plan(
        &mut self,
        state: &[Val],
        number: NumberOperation,
    ) -> Result<ClosedPlans, String> {
        let NumberOperation::Remainder(quench_runtime::staged::numeric::RemainderOperation {
            destination,
            left,
            right,
            ..
        }) = number
        else {
            return Err("a remainder plan of no remainder".into());
        };
        let operands = [self.binary64(state, left)?, self.binary64(state, right)?];
        let value = self.edge_call(Edge::NumberRemainder, &operands)[0];
        let (domain, zero, divisor_nonzero) = (Domain::Int32, NegativeZero::Exit, false);
        Ok(ClosedPlans {
            number: Some(NumberOperation::Remainder(
                quench_runtime::staged::numeric::RemainderOperation {
                    destination,
                    left,
                    right,
                    domain,
                    zero,
                    divisor_nonzero,
                },
            )),
            float: true,
            host: Some((value, Rep::Float64)),
            ..ClosedPlans::default()
        })
    }

    /// The binary64 of a Number operand.
    fn binary64(&mut self, state: &[Val], operand: Operand) -> Result<ir::Value, String> {
        match self.operand(state, operand)? {
            (Held::Number(value, rank), _) => Ok(self.widen(value, rank, RANK_NUMBER)),
            (_, kind) => Err(format!("a binary64 of {kind:?}")),
        }
    }

    /// Whether `instruction` is a string chain's part (ToString of a primitive, `ops::unary`) of a string held as its
    /// bytes, which is its own part: the bytes go to the result here, and no row runs.
    pub(super) fn bytes_part(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        if !string_part(instruction) {
            return Ok(false);
        }
        let source = instruction.register_b();
        let kind = kinds::register(state, source)?;
        let held = self.read(usize::from(source), &kind);
        if !matches!(held, Held::Bytes(..)) {
            return Ok(false);
        }
        self.write(usize::from(instruction.result_register()), &kind, held);
        Ok(true)
    }

    /// The plan of a string chain's part (ToString of a primitive, `ops::unary`): the part's own value, which its
    /// piece converts where the concatenation is written, as the row's general arm.
    pub(super) fn part_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<ClosedPlans>, String> {
        if !string_part(instruction) {
            return Ok(None);
        }
        let source = instruction.register_b();
        let held = self.read(usize::from(source), &kinds::register(state, source)?);
        let host = match super::register_emit::rep_of(held) {
            (Some(word), rep) => (word, rep),
            (None, rep) => (code::constant(self.b, self.module.pointer, 0), rep),
        };
        Ok(Some(ClosedPlans {
            host: Some(host),
            ..ClosedPlans::default()
        }))
    }

    /// The Number operation a numeric `Binary` at `pc` is on its operands' kinds (`ops::number`, which the
    /// analysis defines its kind by), for its staged row to run (`closed::ClosedPlans::number`).
    pub(super) fn number_plan(
        &self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Option<NumberOperation> {
        let op = instruction.op();
        // A dense `switch`'s case slot of an int32 discriminant: the int32 arm of the row.
        if let Some(
            operation @ NumberOperation::IntCase(
                quench_runtime::staged::numeric::IntCaseOperation { source, .. },
            ),
        ) = Operation::<u64, ()>::number_of(instruction)
        {
            let cx = self.context();
            return (kinds::operand(&cx, state, source).ok()?.rank() == Some(RANK_INT32))
                .then_some(operation);
        }
        // A `Binary` of an arithmetic operator, or its specialized form (`NumericAdd`, `NumericMultiply`), which the
        // analysis types by the same `ops::number` (`ops::value`).
        let arithmetic = ops::arithmetic(instruction);
        if !arithmetic
            && (op.immediate_role() != ImmediateRole::BinaryOperator
                || op.control_flow_layout() == ControlFlowLayout::ConditionalJump)
        {
            return None;
        }
        let cx = self.context();
        let operator = instruction.binary_operator();
        let kinds = ops::numeric_pair(
            operator,
            &kinds::operand(&cx, state, instruction.operand_b()).ok()?,
            &kinds::operand(&cx, state, instruction.operand_c()).ok()?,
        );
        let constants = [
            ops::constant_number(&cx, instruction.operand_b()),
            ops::constant_number(&cx, instruction.operand_c()),
        ];
        ops::number(
            instruction,
            (&kinds.0, &kinds.1),
            constants,
            cx.bodies.truncated(cx.function, pc),
        )
        .map(|(operation, _)| operation)
    }

    /// Whether the bitwise operator at `instruction` converts every binary64 operand by its truncation alone
    /// (`reals::truncates`), so its row needs no range test (`closed::ClosedPlans::truncated`).
    pub(super) fn truncating(&self, state: &[Val], instruction: WideInstruction) -> bool {
        let cx = self.context();
        matches!(
            Operation::<u64, ()>::number_of(instruction),
            Some(NumberOperation::Bitwise(
                quench_runtime::staged::numeric::BitwiseOperation { .. }
            ))
        ) && [instruction.operand_b(), instruction.operand_c()]
            .into_iter()
            .all(|operand| {
                kinds::operand(&cx, state, operand).is_ok_and(|kind| super::reals::truncates(&kind))
            })
    }

    /// `Error.prototype.toString` of the error record `error` (`unwind::ERROR_WORDS`): its class's name, then `": "`
    /// and its message where it has one, built by the text rows into arena bytes.
    pub(super) fn error_text(&mut self, error: ir::Value) -> Held {
        let pointer = self.module.pointer;
        let word = |at| sealed::Place::word(at, sealed::Held::Word);
        let [class, message, length] =
            [0, 1, 2].map(|at| quench_layers::engine::closed::field_read(self.b, error, word(at)));
        let names = super::host::unwind::ERROR_NAMES;
        let name_bytes: Vec<ir::Value> = names
            .iter()
            .map(|name| self.data.address(self.b, name.as_bytes().to_vec(), pointer))
            .collect();
        let name_lengths: Vec<ir::Value> = names
            .iter()
            .map(|name| code::constant(self.b, pointer, name.len() as i64))
            .collect();
        let (name, name_length) = (
            code::chosen(self.b, class, &name_bytes),
            code::chosen(self.b, class, &name_lengths),
        );
        let separator = self.data.address(self.b, b": ".to_vec(), pointer);
        let none = code::constant(self.b, pointer, 0);
        let two = code::constant(self.b, pointer, 2);
        let separator_length = code::nonzero_or(self.b, length, two, none);
        self.edge_call(Edge::TextBegin, &[]);
        self.edge_call(Edge::TextBytes, &[name, name_length]);
        self.edge_call(Edge::TextBytes, &[separator, separator_length]);
        self.edge_call(Edge::TextBytes, &[message, length]);
        let length_at = self.length_slot();
        let bytes = self.edge_call(Edge::TextEnd, &[length_at])[0];
        Held::Bytes(bytes, code::slot_word(self.b, pointer, length_at))
    }

    /// Captures `held`, of kind `kind`, as the piece `side` of the concatenation at `pc`: an error as its text
    /// (`error_text`).
    pub(super) fn capture(&mut self, pc: u32, side: u8, held: Held, kind: &Val) {
        let held = match (held, kind) {
            (Held::Pointer(error), Val::Failure) => self.error_text(error),
            // A string value's text: its bytes past its length word.
            (Held::Pointer(string), Val::Str) => {
                let (bytes, length) = code::string_text(self.b, string);
                Held::Bytes(bytes, length)
            }
            (held, _) => held,
        };
        match held {
            Held::Number(value, rank) => {
                let var = self.vars.get(self.b, Key::Piece(pc, side, rank));
                self.b.def_var(var, value);
            }
            Held::Bytes(bytes, length) => {
                let (bytes_var, length_var) = (
                    self.vars.get(self.b, Key::PieceBytes(pc, side)),
                    self.vars.get(self.b, Key::PieceLength(pc, side)),
                );
                self.b.def_var(bytes_var, bytes);
                self.b.def_var(length_var, length);
            }
            Held::Known | Held::Pointer(_) | Held::Boolean(_) => {}
        }
    }

    /// The call of `site`, which its row decoded (`closed::Stepped::Call`): a construction of a known
    /// class, the host's log edge, a closed function, or a dispatch over a method's union of targets.
    pub(super) fn called(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        site: Invocation,
    ) -> Result<Held, String> {
        let (Callee::Register(callee), Arguments::Window { first, count }) =
            (site.callee, site.arguments)
        else {
            return Err(format!("a call of {:?}", site.callee));
        };
        let window = RegisterWindow { base: first, count };
        let receiver = match site.receiver {
            Receiver::Allocated => return self.construct(pc, state, callee, window),
            Receiver::Register(receiver) => receiver,
            receiver => return Err(format!("a call with receiver {receiver:?}")),
        };
        match kinds::register(state, callee)? {
            Val::Log => {
                for at in 0..window.count {
                    if at > 0 {
                        self.edge_call(Edge::LineSpace, &[]);
                    }
                    let slot = usize::from(window.base + at);
                    let kind = kinds::register(state, window.base + at)?;
                    super::print::print(self, super::print::Sink::Line, slot, &kind)?;
                }
                self.edge_call(Edge::LineEnd, &[]);
                Ok(Held::Known)
            }
            // `console.log` bound to its console is `console.log` (`ops::call`), a whole value.
            Val::LogBind => Ok(Held::Known),
            Val::Closure(function) => {
                let function = self.module.analysis.bodies.callee(self.index, pc, function);
                self.call_method(state, function, None, receiver, window)
            }
            // A bound closure passes its maker's record, the closure's word.
            Val::Bound(function) => {
                let Held::Pointer(record) = self.read(usize::from(callee), &Val::Bound(function))
                else {
                    return Err("a bound closure of no record".into());
                };
                let function = self.module.analysis.bodies.callee(self.index, pc, function);
                self.call_method(state, function, Some(record), receiver, window)
            }
            Val::Closures(functions, false) => {
                self.call_closures(state, instruction, &functions.get())
            }
            // `f.call(receiver, ...)`: `f`'s call, its first argument `this` and the rest its arguments.
            Val::Invoke(function) if window.count > 0 => {
                let function = self.module.analysis.bodies.callee(self.index, pc, function);
                let arguments = RegisterWindow {
                    base: window.base + 1,
                    count: window.count - 1,
                };
                self.call_method(state, function, None, window.base, arguments)
            }
            // `f.apply(t, arguments)`: `f`'s call, `t` its `this` and the function's own arguments its arguments.
            Val::Apply(function) if site.forwards && window.count > 0 => {
                self.forwarded(pc, state, function, window)
            }
            Val::Method(atom) => self.dispatch(pc, state, instruction, atom),
            Val::Push(site) => self.push_register(state, site, receiver, window.base),
            Val::Pop(array) => self.pop(pc, state, array, receiver, site.result),
            Val::Join(site) => self.join(state, site, receiver, window),
            Val::MathFunction(native) => self.math_call(state, native, window),
            // `Date.now()` reads the clock; a Date's `getTime` and `valueOf` its time value, which it holds whole.
            Val::Builtin(Native::DateNow) => Ok(self.time_value()),
            Val::Builtin(Native::DateGetTime | Native::DateValueOf) => {
                Ok(self.read(usize::from(receiver), &Val::Date))
            }
            Val::Builtin(native) => match builtins::math_row(native) {
                Some(call) => self.math_row_call(state, call, window),
                None => self.builtin_call(pc, state, site.result, window),
            },
            Val::NumberMethod(index) => self.number_method(state, index, receiver, window),
            // `charCodeAt` of a line at an index below its length: its unit (`stdin_lines`).
            Val::CharCodeAt
                if kinds::register(state, receiver)? == Val::Line && window.count > 0 =>
            {
                self.line_unit(state, receiver, window.base)
            }
            Val::CharCodeAt if kinds::register(state, receiver)? == Val::Str => {
                self.string_unit(state, receiver, window)
            }
            Val::FromCharCode => self.unit_string(state, window),
            Val::Matcher(method) => {
                self.regexp_call(state, method, (pc, site.result), (receiver, window))
            }
            Val::CharAt if kinds::register(state, receiver)? == Val::Str => {
                self.string_char(state, receiver, window)
            }
            // `charCodeAt` of a Static text at a Static index: the code unit the analysis folded (`ops::call`).
            Val::CharCodeAt => match self.after(pc)?.get(usize::from(site.result)) {
                Some(Val::Int(unit)) if unit.min == unit.max => Ok(Held::Number(
                    code::constant(self.b, types::I32, i64::from(unit.min)),
                    RANK_INT32,
                )),
                kind => self.text_unit(state, receiver, window, kind),
            },
            // `charAt` of a Static text: the text the analysis folded, or a string value off the text's table.
            Val::CharAt => match self.after(pc)?.get(usize::from(site.result)) {
                Some(Val::Text(_)) => Ok(Held::Known),
                _ => self.text_char(state, receiver, window),
            },
            Val::Substr => self.bytes_suffix(state, receiver, window),
            Val::Substring(_) => self.string_slice(state, receiver, window),
            Val::OwnString => Ok(self.read(usize::from(receiver), &Val::Str)),
            // `String(value)`: the value captured as its text's one part (`ops::call`).
            Val::Constructor(kinds::Intrinsic::String) => {
                if window.count > 0 {
                    let kind = kinds::register(state, window.base)?;
                    let held = self.read(usize::from(window.base), &kind);
                    self.capture(pc as u32, 0, held, &kind);
                }
                Ok(Held::Known)
            }
            Val::Constructor(intrinsic) if super::heap::ERRORS.contains(&intrinsic) => {
                Ok(Held::Pointer(self.failure(pc, state, intrinsic, window)?))
            }
            // Standard input's next line; `createInterface`'s interface, a value the build holds whole (`stdin_lines`).
            Val::LineNext => self.next_line(),
            Val::Export(_) => Ok(Held::Known),
            callee => Err(format!("a call of {callee:?}")),
        }
    }

    /// A call of `Number.prototype` method `index` (`ops::NUMBER_METHODS`) on the Number in `receiver`: its edge row
    /// writes the text into the arena and answers its bytes, their length in a frame slot.
    fn number_method(
        &mut self,
        state: &[Val],
        index: u8,
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let (_, edge, _, _, absent) = ops::NUMBER_METHODS[usize::from(index)];
        let value = match self.read(usize::from(receiver), &kinds::register(state, receiver)?) {
            Held::Number(value, rank) => self.widen(value, rank, RANK_NUMBER),
            _ => return Err("a Number method of no Number".into()),
        };
        let argument = match window.count {
            0 => Val::Undefined,
            _ => kinds::register(state, window.base)?,
        };
        let digits = match (&argument, absent) {
            (Val::Undefined, Some(absent)) => code::constant(self.b, ir::types::I32, absent),
            (argument, _) => match self.read(usize::from(window.base), argument) {
                Held::Number(digits, RANK_INT32) => digits,
                _ => return Err("a Number method's digits that are no int32".into()),
            },
        };
        let pointer = self.module.pointer;
        let length_at = self.length_slot();
        let bytes = self.edge_call(edge, &[value, digits, length_at])[0];
        let length = code::slot_word(self.b, pointer, length_at);
        Ok(Held::Bytes(bytes, length))
    }

    /// A call of a Math row (`builtins::math_row`): its Number operands (an Int's, widened), the row emitted by
    /// `closed_math::math_row` over the Emit stage, its result a Number, or an int32 for `Math.imul`, whose operands
    /// are their ToInt32 (an int32 as it is).
    fn math_row_call(
        &mut self,
        state: &[Val],
        call: quench_runtime::staged::call_native::MathCall,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let int32_operands = matches!(call, quench_runtime::staged::call_native::MathCall::Imul);
        let mut operands = Vec::with_capacity(usize::from(window.count));
        for at in 0..window.count {
            let register = window.base + at;
            let kind = kinds::register(state, register)?;
            match self.read(usize::from(register), &kind) {
                Held::Number(value, RANK_INT32) if int32_operands => operands.push(value),
                Held::Number(value, rank) => {
                    let number = self.widen(value, rank, RANK_NUMBER);
                    operands.push(match int32_operands {
                        true => quench_layers::engine::closed_math::int32_of_number(self.b, number),
                        false => number,
                    });
                }
                _ => return Err(format!("a Math row of {kind:?}")),
            }
        }
        let row = quench_layers::engine::closed_math::math_row(self.b, call, &operands);
        match row {
            Some((quench_runtime::staged::numeric::Domain::Float64, word)) => {
                Ok(Held::Number(word, RANK_NUMBER))
            }
            Some((quench_runtime::staged::numeric::Domain::Int32, word)) => {
                Ok(Held::Number(word, RANK_INT32))
            }
            _ => Err("a Math row the staged rows do not cover".into()),
        }
    }

    /// A call of a builtin (`builtins::call`): the folded int32 its result holds, or the argument's own Int, which
    /// the call answers unchanged (`parseInt` of an integer).
    fn builtin_call(
        &mut self,
        pc: usize,
        state: &[Val],
        result: impl Into<usize>,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        match self.after(pc)?.get(result.into()) {
            Some(Val::Int(value)) if value.min == value.max => Ok(Held::Number(
                code::constant(self.b, types::I32, value.min),
                RANK_INT32,
            )),
            Some(Val::Int(_)) => {
                let argument = kinds::register(state, window.base)?;
                Ok(self.read(usize::from(window.base), &argument))
            }
            kind => Err(format!("a builtin's result of {kind:?}")),
        }
    }

    /// A call of `Math` function `native` (`ops::math_edge`): its edge row of the window's Numbers as binary64s,
    /// NaN for each it is not passed.
    fn math_call(
        &mut self,
        state: &[Val],
        native: Native,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let (edge, reads) = ops::math_edge(native).ok_or("a Math function with no edge row")?;
        let mut numbers = Vec::with_capacity(reads);
        for at in 0..reads as u16 {
            numbers.push(match at < window.count {
                true => {
                    let register = window.base + at;
                    let kind = kinds::register(state, register)?;
                    // An object's Number is its `valueOf`'s answer, called with it as `this` (`ops::to_number`).
                    let held = match kind.clone() {
                        Val::Object(class) => {
                            let function = ops::value_of(
                                self.module.program,
                                &self.module.analysis.facts,
                                class,
                            )
                            .ok_or("ToNumber of an object with no valueOf")?;
                            let none = RegisterWindow { base: 0, count: 0 };
                            self.call_method(state, function, None, register, none)?
                        }
                        kind => self.read(usize::from(register), &kind),
                    };
                    match held {
                        Held::Number(value, rank) => self.widen(value, rank, RANK_NUMBER),
                        _ => return Err(format!("a Math function of {kind:?}")),
                    }
                }
                false => code::number(self.b, f64::NAN),
            });
        }
        let result = self.edge_call(edge, &numbers)[0];
        Ok(Held::Number(result, RANK_NUMBER))
    }

    /// A push of the value in `value` onto the growing array of literal `site` in `receiver`: the value as a word of
    /// the kind its values are held in, appended by the push edge, which answers the new length.
    pub(super) fn push_register(
        &mut self,
        state: &[Val],
        site: (u32, u32),
        receiver: u16,
        value: u16,
    ) -> Result<Held, String> {
        let values = self
            .module
            .analysis
            .facts
            .grown(site)
            .cloned()
            .ok_or("a push of an array no push grows")?;
        let array = match self.read(usize::from(receiver), &kinds::register(state, receiver)?) {
            Held::Pointer(array) => array,
            _ => return Err("a push to no array".into()),
        };
        let kind = kinds::register(state, value)?;
        let held = self.read(usize::from(value), &kind);
        let (edge, word) = self.pushed_word(held, &kind, &values)?;
        Ok(Held::Number(
            self.pushed(array, edge, word),
            kinds::RANK_INT32,
        ))
    }

    /// Appends `word` to the growing array `array` and answers its new length: in place where its values have room
    /// (its length below their capacity, `heap::GROWN_CAPACITY`), else by the push edge `edge`, which moves them to
    /// twice the room first (`arena::quench_array_push`). Either path leaves the arrays' headers reloaded.
    fn pushed(&mut self, array: ir::Value, edge: Edge, word: ir::Value) -> ir::Value {
        let int32 = |at| sealed::Place::word(at, sealed::Held::Int32);
        let length = closed::field_read(self.b, array, int32(super::heap::GROWN_LENGTH));
        let capacity = closed::field_read(self.b, array, int32(super::heap::GROWN_CAPACITY));
        let (room, full, done) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        let grown = self.b.append_block_param(done, types::I32);
        code::branch_below(self.b, length, capacity, room, full);
        self.b.switch_to_block(room);
        let values_place = sealed::Place::word(super::heap::GROWN_VALUES, sealed::Held::Word);
        let values = closed::field_read(self.b, array, values_place);
        let held = match edge {
            Edge::ArrayPushNumber => sealed::Held::Float64,
            _ => sealed::Held::Word,
        };
        let address = closed::element(self.b, values, length);
        closed::element_write(self.b, address, sealed::Place::word(0, held), word);
        let longer = code::incremented(self.b, length);
        closed::field_write(self.b, array, int32(super::heap::GROWN_LENGTH), longer);
        self.reload_headers();
        code::jump(self.b, done, &[longer]);
        self.b.switch_to_block(full);
        let pushed = self.edge_call(edge, &[array, word])[0];
        code::jump(self.b, done, &[pushed]);
        self.b.switch_to_block(done);
        grown
    }

    /// The word of a pushed value of kind `kind`, held as `held`, that an array of `values` takes, and the push edge
    /// that takes it: an int32 sign-extended, an int32-or-absent its word, an address as it is, a string its string
    /// value (`print::string`), a value in an array of dynamic words its word (`Emitter::boxed`); a binary64 by the edge
    /// that takes one.
    fn pushed_word(
        &mut self,
        held: Held,
        kind: &Val,
        values: &Val,
    ) -> Result<(Edge, ir::Value), String> {
        Ok(match (held, values.held_rank()) {
            (Held::Number(value, from), Some(RANK_INT32)) if from == RANK_INT32 => {
                (Edge::ArrayPush, code::sign_extended(self.b, value))
            }
            (Held::Number(value, from), Some(rank @ kinds::RANK_OPTIONAL)) => {
                (Edge::ArrayPush, self.widen(value, from, rank))
            }
            (Held::Number(value, from), Some(rank)) => {
                (Edge::ArrayPushNumber, self.widen(value, from, rank))
            }
            (held, None) if *values == Val::Str => {
                (Edge::ArrayPush, super::print::string(self, held, kind)?)
            }
            (held, _) if matches!(values, Val::Dynamic(..)) => (Edge::ArrayPush, self.boxed(held, kind)?),
            (Held::Pointer(value), None) if values.is_pointer() => (Edge::ArrayPush, value),
            _ => return Err(format!("a push of {kind:?} to values of {values:?}")),
        })
    }

    /// `array.pop()` of a growing array of pointers (`ops::call`), in place: its last word, cleared in its values (a popped
    /// value stays alive only while the caller holds it), or the word the result's kind holds `undefined` as where the
    /// array is empty.
    fn pop(
        &mut self,
        pc: usize,
        state: &[Val],
        site: (u32, u32),
        receiver: u16,
        result: u16,
    ) -> Result<Held, String> {
        let array = match self.read(usize::from(receiver), &kinds::register(state, receiver)?) {
            Held::Pointer(array) => array,
            _ => return Err("a pop of no array".into()),
        };
        if self.module.analysis.facts.grown(site).is_none() {
            return Err("a pop of an array no push grows".into());
        }
        let absent = match self.after(pc)?.get(usize::from(result)) {
            Some(Val::Union(_, true)) => super::register_emit::UNDEFINED_WORD,
            Some(kind) if kind.is_pointer() => 0,
            kind => return Err(format!("a pop answering {kind:?}")),
        };
        let absent = code::constant(self.b, types::I64, absent as i64);
        Ok(Held::Pointer(self.popped(array, absent)))
    }

    /// Removes the last word of the growing array `array` and answers it, else `absent` where it is empty; the arrays'
    /// headers are reloaded after.
    fn popped(&mut self, array: ir::Value, absent: ir::Value) -> ir::Value {
        let length_place = sealed::Place::word(super::heap::GROWN_LENGTH, sealed::Held::Int32);
        let length = closed::field_read(self.b, array, length_place);
        let (held, empty, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        let word = self.b.append_block_param(done, types::I64);
        code::branch(self.b, length, held, empty);
        self.b.switch_to_block(empty);
        code::jump(self.b, done, &[absent]);
        self.b.switch_to_block(held);
        let shorter = code::offset(self.b, length, -1);
        closed::field_write(self.b, array, length_place, shorter);
        let values = closed::field_read(self.b, array, sealed::Place::word(super::heap::GROWN_VALUES, sealed::Held::Word));
        let address = closed::element(self.b, values, shorter);
        let slot = sealed::Place::word(0, sealed::Held::Word);
        let last = closed::element_read(self.b, address, slot);
        let cleared = code::constant(self.b, types::I64, 0);
        closed::element_write(self.b, address, slot, cleared);
        self.reload_headers();
        code::jump(self.b, done, &[last]);
        self.b.switch_to_block(done);
        word
    }

    /// `array.join(separator)` of a growing array of strings (`ops::call`): each string value's bytes, the
    /// separator's before every one past the first, written by the text rows into one string value (`Val::Str`).
    fn join(
        &mut self,
        state: &[Val],
        site: (u32, u32),
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let pointer = self.module.pointer;
        let separator = match window.count {
            0 => ",".to_string(),
            _ => match kinds::register(state, window.base)? {
                Val::Text(text) => text.to_string(),
                other => return Err(format!("a join with {other:?}")),
            },
        };
        if self.module.analysis.facts.grown(site) != Some(&Val::Str) {
            return Err("a join of an array of no strings".into());
        }
        let Held::Pointer(array) =
            self.read(usize::from(receiver), &kinds::register(state, receiver)?)
        else {
            return Err("a join of no array".into());
        };
        let word = |at| sealed::Place::word(at, sealed::Held::Word);
        let length = quench_layers::engine::closed::field_read(
            self.b,
            array,
            sealed::Place::word(super::heap::GROWN_LENGTH, sealed::Held::Int32),
        );
        let values = quench_layers::engine::closed::field_read(
            self.b,
            array,
            word(super::heap::GROWN_VALUES),
        );
        let separator_bytes = self
            .data
            .address(self.b, separator.as_bytes().to_vec(), pointer);
        let separator_length = code::constant(self.b, pointer, separator.len() as i64);
        let none = code::constant(self.b, pointer, 0);
        self.edge_call(Edge::TextBegin, &[]);
        let (head, body, done) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        let index = self.b.append_block_param(head, types::I32);
        let zero = code::constant(self.b, types::I32, 0);
        code::jump(self.b, head, &[zero]);
        self.b.switch_to_block(head);
        code::branch_below(self.b, index, length, body, done);
        self.b.switch_to_block(body);
        let between = code::nonzero_or(self.b, index, separator_length, none);
        self.edge_call(Edge::TextBytes, &[separator_bytes, between]);
        let at = quench_layers::engine::closed::element(self.b, values, index);
        let string = quench_layers::engine::closed::element_read(self.b, at, word(0));
        let (bytes, count) = code::string_text(self.b, string);
        self.edge_call(Edge::TextBytes, &[bytes, count]);
        let next = code::incremented(self.b, index);
        code::jump(self.b, head, &[next]);
        self.b.switch_to_block(done);
        Ok(Held::Pointer(self.edge_call(Edge::TextString, &[])[0]))
    }

    pub(super) fn piece(&mut self, key: Key) -> ir::Value {
        let var = self.vars.get(self.b, key);
        self.b.use_var(var)
    }
}

/// Which instructions start a block: the first, and each a jump reaches other than by falling
/// through from an instruction that only falls through.
fn leaders(code: &[WideInstruction]) -> Vec<bool> {
    let mut leaders = vec![false; code.len()];
    if let Some(first) = leaders.first_mut() {
        *first = true;
    }
    for (pc, instruction) in code.iter().enumerate() {
        let mut targets = Vec::new();
        quench_runtime::bytecode::for_each_instruction_successor(pc, *instruction, |next| {
            targets.push(next)
        });
        if targets != [pc + 1] {
            for next in targets.into_iter().filter(|next| *next < code.len()) {
                leaders[next] = true;
            }
        }
    }
    leaders
}

impl Emitter<'_, '_> {
    /// The word an int32-or-absent kind holds `undefined` or `null` (`have`, held as `held`) as: `undefined`'s
    /// absent word (`closed_code::ABSENT_INT32`), `null`'s own (`closed_code::NULL_INT32`), which a relation reads as
    /// 0; a value that may be either picks by its word (0 for `null`).
    pub(super) fn absent_optional(&mut self, held: Held, have: &Val) -> ir::Value {
        let null = code::constant(self.b, types::I64, code::NULL_INT32);
        let undefined = code::constant(self.b, types::I64, code::ABSENT_INT32);
        match (have, held) {
            (Val::Null, _) => null,
            (Val::Nullish(None), Held::Pointer(word)) => {
                code::nonzero_or(self.b, word, undefined, null)
            }
            _ => undefined,
        }
    }

    /// The binary64 a Number-or-absent kind holds `undefined` or `null` (`have`, held as `held`) as: `undefined`'s
    /// NaN, `null`'s own NaN (`closed_code::NULL_NUMBER`), which a relation reads as 0; a value that may be either
    /// picks by its word (0 for `null`).
    pub(super) fn absent_number(&mut self, held: Held, have: &Val) -> ir::Value {
        let null = code::number(self.b, f64::from_bits(code::NULL_NUMBER));
        let undefined = code::number(self.b, f64::NAN);
        match (have, held) {
            (Val::Null, _) => null,
            (Val::Nullish(None), Held::Pointer(word)) => {
                code::nonzero_or(self.b, word, undefined, null)
            }
            _ => undefined,
        }
    }
}

/// Whether `kind` is `undefined` or `null` alone, which an `Optional` holds as its absent word
/// (`closed_code::ABSENT_INT32`), a `NumberOptional` as NaN.
/// Whether a slot of kind `have` takes `want`'s word at a join (`Emitter::conform`): a closure, or `null`, joined into
/// a closure set; `undefined` joined into an object kind; an absent value into an optional; a constant boolean into
/// a boolean; a string into a string value; any boxable kind into a dynamic word.
fn conformed(have: &Val, want: &Val) -> bool {
    have != want
        && (matches!(want, Val::Closures(..) | Val::Dynamic(..))
            || (*have == Val::Undefined && want.holds_undefined())
            || (want.may_be_absent() && absent(have))
            || matches!((have, want), (Val::Bool(_), Val::Boolean))
            || (*want == Val::Str && have.string()))
}

pub(super) fn absent(kind: &Val) -> bool {
    matches!(kind, Val::Undefined | Val::Null | Val::Nullish(None))
}

/// The word of `held` where it has `shape`'s held shape: a number of the same rank, or a pointer.
fn same_shape(shape: Held, held: Held) -> Option<ir::Value> {
    match (shape, held) {
        (Held::Number(_, rank), Held::Number(value, other)) if rank == other => Some(value),
        (Held::Pointer(_), Held::Pointer(value)) => Some(value),
        _ => None,
    }
}

/// The index an operand holds as one int in `state` (the analysis's singleton of it), if it does.
fn static_index(state: &[Val], operand: Operand) -> Option<usize> {
    let register = operand.register_index()?;
    match state.get(usize::from(register))? {
        Val::Int(range) if range.min == range.max => usize::try_from(range.min).ok(),
        _ => None,
    }
}

/// Whether `instruction` is a string chain's part: ToString of a primitive (`ops::unary`).
fn string_part(instruction: WideInstruction) -> bool {
    instruction.op().immediate_role() == ImmediateRole::UnaryOperator
        && [
            quench_runtime::bytecode::UNARY_ADD_OPERAND_STRING,
            quench_runtime::bytecode::UNARY_TO_STRING_PRIMITIVE,
        ]
        .contains(&instruction.unary_operator())
}
