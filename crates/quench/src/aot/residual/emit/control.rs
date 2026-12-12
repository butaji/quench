//! Control flow of a residual function: returns, jumps and edges, and the handlers that catch thrown errors.
use super::super::kinds::{RANK_INT32, RANK_OPTIONAL, Val};
use super::super::lower::{Edge, Key};
use super::super::{kinds, ops};
use super::{Emitter, Held, conformed};
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::ir::types;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{ControlFlowLayout, WideInstruction};
use quench_runtime::staged::meaning;
use quench_runtime::staged::sealed::{Held::Word, Place};

impl<'a, 'f> Emitter<'a, 'f> {
    /// Returns `held`, of kind `kind`, from the function: `main` returns the exit status 0.
    pub(in crate::aot::residual) fn ret(&mut self, held: Held, kind: &Val) -> Result<(), String> {
        // A value no solve reached (a call whose callee only restarts): the return is never taken.
        if *kind == Val::Unset {
            self.trap();
            return Ok(());
        }
        let returns = self.kinds.returns;
        let held = self.conform(held, kind, &returns)?;
        if self.kinds.regions.function {
            let var = self.vars.get(self.b, Key::Mark(None));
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
    pub(in crate::aot::residual) fn jump(&mut self, from: usize, to: usize) -> Result<(), String> {
        // A field read of `null` or `undefined` faults at its load and raises there (`ops::faults`), and a call that
        // raises never returns (`kinds::raises`): control never leaves it, and the solve reached nothing past it.
        let never_leaves = |emitter: &Self| -> Result<bool, String> {
            let instruction = emitter.code[from];
            Ok(ops::faults(&emitter.state(from)?, instruction)
                || super::super::kinds::raises(instruction, &emitter.after(from)?))
        };
        if !self.kinds.states.reached(to) && never_leaves(self)? {
            code::unreachable(self.b);
            return Ok(());
        }
        let after = self.after(from)?;
        // The kinds the edge leaves, as the analysis narrowed them where it joined them into `to` (`heap::narrowed`:
        // a maybe-null object is `null` on its falsy edge).
        let cx = self.context();
        let edge =
            super::super::heap::narrowed(&cx, &after, (from, self.code[from]), to != from + 1)
                .map(std::borrow::Cow::into_owned);
        if let Some(edge) = &edge {
            self.narrow_words(&after, edge);
        }
        self.enter(edge.as_deref().unwrap_or(&after), Some(from), to)
    }

    /// Holds each frame slot an edge narrowed from an int32-or-absent value to its int32 (`heap::null_narrowed`) as
    /// that int32, which the edge's readers take.
    pub(super) fn narrow_words(&mut self, after: &[Val], edge: &[Val]) {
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
    pub(super) fn frame_slots(&self) -> usize {
        let origin = self.module.analysis.bodies.origin(self.index);
        self.registers + usize::from(self.module.program.function(origin).locals)
    }

    /// Goes from `from` (`None` at the entry) to the instruction at `to` with the kinds `after`, widening what `to`'s kinds
    /// widen. A leader is entered through its block (`edge_block`); any other instruction goes on in the current one.
    pub(super) fn enter(
        &mut self,
        after: &[Val],
        from: Option<usize>,
        to: usize,
    ) -> Result<(), String> {
        let block = self.edge_block(from, to);
        self.convert(after, from, to)?;
        self.exit_steps(from, to)?;
        if self.vars.enters_loop(from, to) {
            self.load_headers(to);
        }
        if let Some(block) = block {
            code::jump(self.b, block, &[]);
        }
        Ok(())
    }

    /// At an edge into the head of a loop whose iterations own their objects (`iteration_regions`): from outside it, takes
    /// the region arena's top from the bump record; from inside it (a back edge), puts it back, freeing what the iteration
    /// took.
    fn iteration_edge(&mut self, from: Option<usize>, to: usize) {
        let Some(&(head, latch)) = self
            .kinds
            .regions
            .iterations
            .iter()
            .find(|(head, _)| *head == to)
        else {
            return;
        };
        let var = self.vars.get(self.b, Key::Mark(Some(head)));
        let (record, place) = (
            self.bump_record(),
            Place::word(super::super::host::REGION_TOP_WORD, Word),
        );
        if from.is_some_and(|from| (head..=latch).contains(&from)) {
            let top = self.b.use_var(var);
            closed::field_write(self.b, record, place, top);
        } else {
            let top = closed::field_read(self.b, record, place);
            self.b.def_var(var, top);
        }
    }

    /// Writes the registers and locals of `after` as the kinds the instruction at `to` holds them, and crosses the edge
    /// from `from` into an owned loop (`iteration_edge`): `enter` without the jump, so a conditional at `to` may be
    /// emitted in place.
    pub(in crate::aot::residual) fn convert(
        &mut self,
        after: &[Val],
        from: Option<usize>,
        to: usize,
    ) -> Result<(), String> {
        let target = self.state(to)?;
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
        self.iteration_edge(from, to);
        Ok(())
    }

    /// The handler that protects the instruction at `pc`, if one does (`kinds::handler`).
    pub(in crate::aot::residual) fn handler(
        &self,
        pc: usize,
    ) -> Option<quench_runtime::bytecode::Handler> {
        let function = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index));
        kinds::handler(function, pc).copied()
    }

    /// Goes to `handler` from the instruction at `pc`, which raised the error record `error`: the kinds before the
    /// instruction, the handler's slot holding the error.
    pub(in crate::aot::residual) fn catch(
        &mut self,
        pc: usize,
        handler: quench_runtime::bytecode::Handler,
        error: ir::Value,
    ) -> Result<(), String> {
        let mut caught = self.state(pc)?;
        if let Some(slot) = self.thrown_slot(handler.slot) {
            *caught
                .get_mut(slot)
                .ok_or("a thrown value past the frame")? = Val::Failure;
            self.write(slot, &Val::Failure, Held::Pointer(error));
        }
        // A function that shares its locals keeps them in its record, where its local rows read them (`slot_plan`).
        if let Some(quench_runtime::bytecode::ThrownValueSlot::Local(local)) = handler.slot {
            self.store_thrown_local(local, error)?;
        }
        self.enter(&caught, Some(pc), handler.target as usize)
    }

    /// The frame slot a handler's thrown value lands in: a register, or a local past the registers.
    fn thrown_slot(
        &self,
        slot: Option<quench_runtime::bytecode::ThrownValueSlot>,
    ) -> Option<usize> {
        match slot {
            Some(quench_runtime::bytecode::ThrownValueSlot::Register(register)) => {
                Some(usize::from(register))
            }
            Some(quench_runtime::bytecode::ThrownValueSlot::Local(local)) => {
                Some(self.registers + usize::from(local))
            }
            None => None,
        }
    }

    /// Writes a thrown value into the record of a boxed function's local, unless the local's kind is whole.
    fn store_thrown_local(&mut self, local: u16, error: ir::Value) -> Result<(), String> {
        let facts = &self.module.analysis.facts;
        if !facts.is_boxed(self.index) {
            return Ok(());
        }
        let kind = facts
            .env
            .get(self.index as usize)
            .and_then(|locals| locals.get(usize::from(local)))
            .cloned()
            .unwrap_or(Val::Unset);
        if kind.whole() {
            return Ok(());
        }
        let place = super::super::object_emit::place(
            (1 + usize::from(local)) * super::super::heap::FIELD_BYTES,
            &kind,
        )?;
        let record = self.record_of(self.index);
        quench_layers::engine::closed::field_write(self.b, record, place, error);
        Ok(())
    }

    /// The null object a field read or write at `pc` faults on, where its own function catches: the unwinder passes
    /// this frame for a fault (`unwind::from_fault`), so the object is tested and a `null` or `undefined` one goes to
    /// `handler` with the TypeError the signal edge would throw (`unwind::NULL_READ`).
    pub(super) fn own_fault(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        handler: quench_runtime::bytecode::Handler,
    ) -> Result<(), String> {
        let Some((slot, kind)) = self.faulting_object(state, instruction)? else {
            return Ok(());
        };
        let Held::Pointer(object) = self.read(slot, &kind) else {
            return Err(format!("a field of {kind:?} that holds no pointer"));
        };
        let (present, absent) = (self.b.create_block(), self.b.create_block());
        code::branch_on_nullish(self.b, object, present, absent);
        self.b.set_cold_block(absent);
        self.b.switch_to_block(absent);
        let record = self.nullish_error(pc, object, instruction);
        self.catch(pc, handler, record)?;
        self.b.switch_to_block(present);
        Ok(())
    }

    /// The object a field access at `instruction` reads, as its slot and kind, where `state` says it may be null: a
    /// `this` that may be null is refused, since its function catches.
    fn faulting_object(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, Val)>, String> {
        match kinds::faulting_object(&self.context(), state, instruction) {
            None => Ok(None),
            Some((Some(slot), kind)) => Ok(Some((slot, kind))),
            Some((None, _)) => {
                Err("a field of a `this` that may be null, where its function catches".into())
            }
        }
    }

    /// The TypeError record a null or undefined `object` raises at `pc`: its message is the one its word selects,
    /// `null` or `undefined`, each naming the field `instruction` accesses (`nullish_messages`).
    fn nullish_error(
        &mut self,
        pc: usize,
        object: ir::Value,
        instruction: WideInstruction,
    ) -> ir::Value {
        let [null, undefined] = self.nullish_messages(instruction);
        let pointer = self.module.pointer;
        let lengths = [null.len(), undefined.len()]
            .map(|length| code::constant(self.b, pointer, length as i64));
        let messages = [null, undefined].map(|message| self.data.address(self.b, message, pointer));
        let bytes = code::chosen(self.b, object, &messages);
        let length = code::chosen(self.b, object, &lengths);
        self.error_record(pc, super::super::host::unwind::TYPE_ERROR, bytes, length)
    }

    /// The engine's messages for a field access on `null` or `undefined` (`object_get::species_diagnostics`,
    /// `object_assignment`): the access's verb and gerund, and the field's name.
    fn nullish_messages(&self, instruction: WideInstruction) -> [Vec<u8>; 2] {
        let (verb, gerund, atom) = match super::super::heap::field_lookup_if_role(instruction) {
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
        ["null", "undefined"].map(|kind| {
            format!("Cannot {verb} properties of {kind} ({gerund} '{name}')").into_bytes()
        })
    }

    /// Throws what `register` holds at `pc` (`throw`).
    pub(in crate::aot::residual) fn raise(
        &mut self,
        pc: usize,
        state: &[Val],
        register: u16,
    ) -> Result<(), String> {
        let kind = kinds::register(state, register)?;
        let Held::Pointer(error) = self.read(usize::from(register), &kind) else {
            return Err(format!("a throw of {kind:?}"));
        };
        self.throw(pc, error)
    }

    /// Throws the error record `error` at `pc`: to the handler that protects it in this function, else through the throw
    /// edge, which resumes at a caller's handler (`unwind::quench_throw`) and never returns here.
    pub(in crate::aot::residual) fn throw(
        &mut self,
        pc: usize,
        error: ir::Value,
    ) -> Result<(), String> {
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

    /// Whether the literal at `pc` builds a metatable the residual answered and nothing else reads, which builds no
    /// object (`metatables::sole_reader`, `Facts::unread_metatables`).
    fn unread_metatable(&self, pc: usize) -> bool {
        let analysis = self.module.analysis;
        analysis
            .bodies
            .literal_class(self.index, pc)
            .is_some_and(|class| analysis.facts.unread_metatables.contains(class as usize))
    }

    /// The one successor a two-way jump at `pc` has where the analysis reaches only it: its test is decided by
    /// what the build knows (a Static input), so it folds to a jump and its operands are not read (Jones: no
    /// residual row computes what the static input determines).
    pub(in crate::aot::residual) fn decided(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<usize> {
        if meaning::is_require_object_coercible(instruction) {
            return self.present_guard(pc, instruction);
        }
        // A metatable the residual answered and nothing reads builds no object: its literal is a fold (`metatables`).
        if self.unread_metatable(pc) {
            return Some(pc + 1);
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

    /// The guard of a value proved present, which never fails: it folds to nothing, its one successor being the next
    /// instruction (`kinds::transfer` declines any other).
    fn present_guard(&self, pc: usize, instruction: WideInstruction) -> Option<usize> {
        let operand = self
            .kinds
            .states
            .slot(pc, usize::from(instruction.register_b()));
        operand
            .filter(|kind| super::super::kinds::present(kind))
            .map(|_| pc + 1)
    }
}
