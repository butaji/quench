//! Control flow of one residual function: the jumps between blocks and the conversions they make, the
//! returns, and the comparisons a jump's kinds decide.
use super::*;

impl Emitter<'_, '_> {
    /// Returns `held`, of kind `kind`, from the function: `main` returns the exit status 0.
    pub(in crate::aot::residual) fn ret(&mut self, held: Held, kind: &Val) -> Result<(), String> {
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
    pub(in crate::aot::residual) fn jump(&mut self, from: usize, to: usize) -> Result<(), String> {
        let after = self.after(from)?;
        // The kinds the edge leaves, as the analysis narrowed them where it joined them into `to` (`heap::narrowed`:
        // a maybe-null object is `null` on its falsy edge).
        let cx = self.context();
        let edge = heap::narrowed(&cx, &after, (from, self.code[from]), to != from + 1)
            .map(std::borrow::Cow::into_owned);
        self.enter(edge.as_deref().unwrap_or(&after), Some(from), to)
    }

    /// Goes from `from` (`None` at the entry) to the instruction at `to` with the kinds `after`, widening what `to`'s kinds
    /// widen. A leader is entered through its block (`edge_block`); any other instruction goes on in the current one.
    pub(in crate::aot::residual) fn enter(
        &mut self,
        after: &[Val],
        from: Option<usize>,
        to: usize,
    ) -> Result<(), String> {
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
    pub(in crate::aot::residual) fn convert(
        &mut self,
        after: &[Val],
        to: usize,
    ) -> Result<(), String> {
        let target = self
            .kinds
            .states
            .get(to)
            .cloned()
            .flatten()
            .ok_or_else(|| {
                format!(
                    "a jump to the unreached instruction {to} of function {}",
                    self.index
                )
            })?;
        // The frame's registers and locals; the analysis's own entries past them (`heap::capture_home`) hold no word.
        let frame = self.registers
            + usize::from(
                self.module
                    .program
                    .function(self.module.analysis.bodies.origin(self.index))
                    .locals,
            );
        for (slot, (have, want)) in after.iter().zip(&target).enumerate().take(frame) {
            if joins_as_word(have, want) {
                let held = self.read(slot, have);
                let held = self.conform(held, have, want)?;
                self.write(slot, want, held);
            } else {
                self.widen_slot(slot, have, want);
            }
        }
        Ok(())
    }

    /// Widens the number in frame `slot`, of kind `have`, to the rank `want` holds: never narrower.
    fn widen_slot(&mut self, slot: usize, have: &Val, want: &Val) {
        let (Some(have_rank), Some(want_rank)) = (have.held_rank(), want.held_rank()) else {
            return;
        };
        if have_rank == want_rank {
            return;
        }
        if let Held::Number(value, _) = self.read(slot, have) {
            let value = self.widen(value, have_rank, want_rank);
            self.write(slot, want, Held::Number(value, want_rank));
        }
    }

    /// A comparison jump: to its target where the comparison fails, else on.
    /// The one successor a two-way jump at `pc` has where the analysis reaches only it: its test is decided by
    /// what the build knows (a Static input), so it folds to a jump and its operands are not read (Jones: no
    /// residual row computes what the static input determines).
    pub(in crate::aot::residual) fn decided(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<usize> {
        if meaning::is_require_object_coercible(instruction) {
            return self.decided_guard(pc, instruction);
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
        let reached = |to: usize| self.kinds.states.get(to).is_some_and(Option::is_some);
        let (on, taken) = (pc + 1, instruction.jump_target() as usize);
        match (reached(on), reached(taken)) {
            (true, false) => Some(on),
            (false, true) => Some(taken),
            _ => None,
        }
    }

    /// The answer of the comparison a jump at `pc` makes, where its operands' kinds decide it (`ops::decided_comparison`).
    /// A guard of a value proved present never fails: it folds to nothing (`kinds::transfer` declines any other).
    fn decided_guard(&self, pc: usize, instruction: WideInstruction) -> Option<usize> {
        let operand = self
            .kinds
            .states
            .get(pc)
            .and_then(Option::as_ref)
            .and_then(|state| state.get(usize::from(instruction.register_b())));
        operand.filter(|kind| kinds::present(kind)).map(|_| pc + 1)
    }

    /// Whether the comparison of the jump at `pc` holds, where the kinds of its operands decide it.
    fn decided_comparison(&self, pc: usize, instruction: WideInstruction) -> Option<bool> {
        let cx = self.context();
        let state = self.kinds.states.get(pc)?.as_ref()?;
        let left = kinds::operand(&cx, state, instruction.operand_b()).ok()?;
        let right = kinds::operand(&cx, state, instruction.operand_c()).ok()?;
        ops::decided_comparison(instruction.binary_operator_field(), &left, &right)
    }

    /// Reloads the headers of the growing arrays the instruction at `self.at` finds in registers, after a call that may
    /// have grown them (`register_emit::reload_headers`).
    pub(in crate::aot::residual) fn reload_headers(&mut self) {
        self.reload_headers_at(self.at);
    }

    /// Continues at `block`, the leader of the instruction at `pc`. A handler's block is entered only by a throwing
    /// call, which may have grown the arrays a register holds, so it reloads their headers (`reload_headers_at`).
    pub(in crate::aot::residual) fn enter_block(&mut self, block: ir::Block, pc: usize) {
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
    pub(in crate::aot::residual) fn reload_headers_at(&mut self, pc: usize) {
        if self.vars.looped(pc) {
            self.load_headers(pc);
        }
    }

    /// Defines the header variables of the growing arrays the instruction at `pc` finds in registers.
    fn load_headers(&mut self, pc: usize) {
        let kinds = self.kinds;
        if let Some(Some(state)) = kinds.states.get(pc) {
            register_emit::reload_headers(self.b, &mut self.vars, state);
        }
    }
}

/// Which instructions start a block: the first, and each a jump reaches other than by falling
/// through from an instruction that only falls through.
fn leaders(code: &[WideInstruction]) -> BitSet {
    let mut leaders = BitSet::new(code.len());
    leaders.checked_insert(0);
    for (pc, instruction) in code.iter().enumerate() {
        let mut targets = Vec::new();
        quench_runtime::bytecode::for_each_instruction_successor(pc, *instruction, |next| {
            targets.push(next)
        });
        if targets != [pc + 1] {
            for next in targets.into_iter().filter(|next| *next < code.len()) {
                leaders.insert(next);
            }
        }
    }
    leaders
}

/// The leaders of the function at `index`: those of its code, and each handler's target (its landing is a block).
pub(in crate::aot::residual) fn block_leaders(
    module: &Module<'_>,
    index: u32,
    code: &[WideInstruction],
) -> BitSet {
    let bodies = &module.analysis.bodies;
    let mut leaders = leaders(code);
    // A handler starts a block: the landing of each call its range protects jumps there.
    for handler in &module.program.function(bodies.origin(index)).handlers {
        leaders.checked_insert(handler.target as usize);
    }
    leaders
}

/// The block of each reached leader (`None` for an instruction no block enters), and the loops emitted twice
/// (`loop_copy`), which take those blocks.
pub(in crate::aot::residual) fn lowering_blocks(
    b: &mut FunctionBuilder<'_>,
    module: &Module<'_>,
    kinds: &FunctionKinds,
    leaders: &BitSet,
) -> (Vec<Option<ir::Block>>, Vec<loop_copy::Copy>) {
    let blocks: Vec<Option<ir::Block>> = kinds
        .states
        .iter()
        .enumerate()
        .take(leaders.len())
        .map(|(pc, state)| (state.is_some() && leaders.contains(pc)).then(|| b.create_block()))
        .collect();
    let copies = loop_copy::build(b, &blocks, loop_version::plan(module, kinds));
    (blocks, copies)
}

/// Whether a slot of kind `have` joins a kind `want` as a word of its own, not as a rank: a closure, `null` or
/// `undefined` into a closure set or an absent-holding kind, a boolean, a string. `undefined` joined into an object
/// kind takes its own word, and a `null` joined into a closure set takes the set's word.
fn joins_as_word(have: &Val, want: &Val) -> bool {
    (matches!(want, Val::Closures(..))
        || (*have == Val::Undefined && want.holds_undefined())
        || (want.may_be_absent() && absent(have))
        || matches!((have, want), (Val::Bool(_), Val::Boolean))
        || (*want == Val::Str && have.string()))
        && have != want
}
