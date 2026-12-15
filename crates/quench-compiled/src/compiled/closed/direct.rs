//! The direct call a closed call row realizes (`CallPlan::direct`): its words passed to the callee (`this`, then each
//! argument, each under the `Passable` its plan proved), the call through the caller's `CallEmitter`, and its result
//! defined in the call's register. A `super(...)` answers its `this`, not the callee's return.
use super::calls::{Argument, Callee, Called, DirectCall, Receiving};
use super::frame::ClosedFrame;
use super::*;
use quench_runtime::staged::lifetime::{Passable, Ticket};

impl<H: Homes> ClosedFrame<'_, '_, H> {
    /// The direct call `call` emitted in the row, through the caller's emitter. `None` where the frame has no caller to
    /// emit it through, or an operand reads no word.
    pub(super) fn direct_call(&mut self, stage: &mut Emit<'_, '_>, call: &DirectCall) -> Option<Called> {
        let this = if call.answers_this { Some(self.receiving_word(stage, Receiving::This)?) } else { None };
        let mut words = Vec::with_capacity(call.arguments.len() + 1);
        if call.takes_this {
            words.push(self.receiving_word(stage, call.receiver)?);
        }
        for argument in &call.arguments {
            words.push(self.argument_word(stage, *argument)?);
        }
        let callee = Callee {
            number: call.number,
            params: &call.params,
            returns: &call.returns,
            return_rep: call.return_rep,
            noreturn: call.noreturn,
        };
        let results = self.emitters.calls?.invoke(stage.builder, &callee, &words);
        if call.noreturn {
            // The callee never returns normally, so nothing after the call runs.
            closed_code::unreachable(stage.builder);
            return Some(Called::Done { falls: false });
        }
        let answer = match this {
            Some(word) => Some((word, Rep::Word)),
            None => results.first().copied().zip(call.return_rep),
        };
        if let Some((word, rep)) = answer {
            self.homes.write(stage.builder, call.result, word, rep);
        }
        Some(Called::Done { falls: true })
    }

    /// The word a receiver passes as `this`: a register's record under its `Passable`, the frame's `this`, or the absent word.
    fn receiving_word(&mut self, stage: &mut Emit<'_, '_>, receiving: Receiving) -> Option<ir::Value> {
        match receiving {
            Receiving::Register(register, passable) => self.passed_word(stage, register, Rep::Word, passable),
            Receiving::This => self.homes.this(stage.builder),
            Receiving::Absent => Some(closed_code::absent(stage.builder, staged::closed_numbers::Absent::Undefined)),
        }
    }

    /// The word an argument passes: its register read in the representation the callee takes it in, under its `Passable`.
    fn argument_word(&mut self, stage: &mut Emit<'_, '_>, argument: Argument) -> Option<ir::Value> {
        self.passed_word(stage, argument.register, argument.rep, argument.passable)
    }

    /// The word of `register` in representation `rep`, carried under `passable`: the proof is spent at the call.
    fn passed_word(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: quench_runtime::bytecode::Register,
        rep: Rep,
        passable: Ticket<Passable>,
    ) -> Option<ir::Value> {
        let (value, from) = self.operand(stage, Operand::register(register))?;
        let word = convert(stage.builder, value, from, rep).ok()?;
        Some(self.plans.proofs.passable.mint(passable).carry(word).into_word())
    }
}
