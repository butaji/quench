//! The control a row ends in (`closed::Stepped::Control`) and the value a row defines (`value_flow`): each realized as the
//! jump, branch or table it is, with the conditional a defined value flows into fused into its own block (`fused`).
use super::super::emit::Emitter;
use super::super::kinds::Val;
use quench_layers::engine::closed::{self, Flow};
use quench_runtime::bytecode::{Register, WideInstruction};
use quench_runtime::staged::meaning;

impl Emitter<'_, '_> {
    /// Realizes the control a row ended in at `pc`.
    pub(super) fn flow(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        flow: Flow,
    ) -> Result<(), String> {
        match flow {
            Flow::Jump => self.jump(pc, instruction.jump_target() as usize),
            Flow::Return(register) => self.returned(state, register),
            // What the row raises is the register's after it (a throw's operand, or the error a row defined).
            Flow::Raise(register) => {
                let after = self.after(pc)?;
                self.raise(pc, &after, register)
            }
            // The entries are the jump records after the table, the last the default.
            Flow::Table(index, entries) => {
                let blocks: Vec<_> = (0..entries).map(|_| self.b.create_block()).collect();
                closed::table(self.b, index, &blocks);
                for (entry, block) in blocks.into_iter().enumerate() {
                    self.b.switch_to_block(block);
                    self.jump(pc, pc + 1 + entry)?;
                }
                Ok(())
            }
            Flow::Branch(condition) => {
                let (on, taken) = (self.b.create_block(), self.b.create_block());
                closed::branch(self.b, condition, taken, on);
                self.b.switch_to_block(on);
                self.jump(pc, pc + 1)?;
                self.b.switch_to_block(taken);
                self.jump(pc, instruction.jump_target() as usize)
            }
        }
    }

    /// Realizes the jump after the value a row defined at `pc` into `result`. Where that jump leads to a conditional on
    /// `result`, the conditional is emitted here, in the value's own block (`fused`): its test reads the value the row
    /// produced, so a comparison branches without a boolean joined from its predecessors.
    pub(super) fn value_flow(&mut self, pc: usize, result: Option<Register>) -> Result<(), String> {
        let Some(at) = result.and_then(|result| self.fused(pc, result)) else {
            return self.jump(pc, pc + 1);
        };
        let after = self.after(pc)?;
        self.convert(&after, at)?;
        self.at = at;
        self.vars.at = at;
        let state = self.state(at)?;
        let branch = self.code[at];
        match self.decided(at, branch) {
            Some(only) => self.jump(at, only)?,
            None if self.step(at, &state, branch, false)? => {}
            None => {
                return Err(format!(
                    "a conditional at {at} of function {} that no row runs",
                    self.index
                ));
            }
        }
        if meaning::is_jump(self.code[pc + 1]) && self.blocks[pc + 1].is_none() {
            self.skipped = Some(pc + 1);
        }
        Ok(())
    }

    /// The conditional that runs next after `pc` (at its successor, or at a jump's target), when it tests `result` and
    /// no handler protects it.
    fn fused(&self, pc: usize, result: Register) -> Option<usize> {
        let next = *self.code.get(pc + 1)?;
        let at = if meaning::is_jump(next) {
            next.jump_target() as usize
        } else if self.enters_elsewhere(pc + 1, pc) {
            // A fallthrough is fused only into a join another reachable edge enters: the join keeps that edge, so its
            // phi pass has a predecessor (`remove_constant_phis` rejects a join that loses its only one).
            pc + 1
        } else {
            return None;
        };
        let branch = *self.code.get(at)?;
        let conditional = (meaning::is_jump_false(branch) || meaning::is_jump_true(branch))
            && branch.register_a() == result;
        (conditional && self.handler(at).is_none() && !self.is_copy_head(at)).then_some(at)
    }

    /// Whether a reached instruction other than `from` jumps to `to`, so `to` keeps a predecessor when `from` falls
    /// through to it.
    fn enters_elsewhere(&self, to: usize, from: usize) -> bool {
        self.code.iter().enumerate().any(|(pc, instruction)| {
            let mut enters = false;
            if pc != from && self.kinds.states[pc].is_some() {
                quench_runtime::bytecode::for_each_instruction_successor(
                    pc,
                    *instruction,
                    |next| {
                        enters |= next == to;
                    },
                );
            }
            enters
        })
    }

    /// Returns what `register` holds in the kinds `state`.
    pub(super) fn returned(&mut self, state: &[Val], register: Register) -> Result<(), String> {
        let kind = super::super::kinds::register(state, register)?;
        let held = self.read(usize::from(register), &kind);
        self.ret(held, &kind)
    }
}
