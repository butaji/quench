//! The calls a closed call row realizes (`CallPlan`): a direct call's words passed to the callee (`this`, then each argument,
//! each under the `Passable` its plan proved), the call through the caller's `CallEmitter`, and its result defined in the
//! call's register; and the record or `this` a call makes with no callee (`Made`), its message written to it.
use super::calls::{Answer, Argument, Called, Callee, DirectCall, Made, Receiving};
use super::frame::ClosedFrame;
use super::*;
use quench_runtime::bytecode::Register;
use quench_runtime::staged::lifetime::{Passable, Ticket};
use quench_runtime::staged::proofs::MessageSource;

impl<H: Homes> ClosedFrame<'_, '_, H> {
    /// The direct call `call` emitted in the row, through the caller's emitter. `None` where the frame has no caller to
    /// emit it through, or an operand reads no word.
    pub(super) fn direct_call(
        &mut self,
        stage: &mut Emit<'_, '_>,
        call: &DirectCall,
    ) -> Option<Called> {
        let answer = match call.answer {
            Answer::Returned => None,
            Answer::This => Some(self.receiving_word(stage, Receiving::This)?),
            Answer::Record(word) => Some(word),
        };
        let mut words = Vec::with_capacity(call.arguments.len() + 1);
        if call.takes_this {
            words.push(self.receiving_word(stage, call.receiver)?);
        }
        for argument in &call.arguments {
            words.push(self.argument_word(stage, *argument)?);
        }
        let results = self
            .emitters
            .calls?
            .invoke(stage.builder, &callee_of(call), &words);
        if call.noreturn {
            // The callee never returns normally, so nothing after the call runs, and it defines no result.
            closed_code::unreachable(stage.builder);
            return Some(Called::Done { falls: false });
        }
        let answered = match answer {
            Some(word) => Some((word, Rep::Word)),
            None => results.first().copied().zip(call.return_rep),
        };
        if let Some((word, rep)) = answered {
            self.homes.write(stage.builder, call.result, word, rep);
        }
        Some(Called::Done { falls: true })
    }

    /// The record or `this` `made` names, with its message written to it, defined as the call's result in `result`.
    pub(super) fn made_call(
        &mut self,
        stage: &mut Emit<'_, '_>,
        result: Register,
        made: Made,
    ) -> Option<Called> {
        let word = match made {
            Made::Record(record) => record,
            Made::This => self.homes.this(stage.builder)?,
        };
        self.write_message(stage, word)?;
        self.homes.write(stage.builder, result, word, Rep::Word);
        Some(Called::Done { falls: true })
    }

    /// Writes the message of the Error record `record` the running construction makes (`ClosedPlans::message_write`): the
    /// message's word, read from its register or the planned empty string. Writes nothing where the row has no message.
    fn write_message(&mut self, stage: &mut Emit<'_, '_>, record: ir::Value) -> Option<()> {
        let Some(plan) = self.plans.message_write() else {
            return Some(());
        };
        let word = match plan.source {
            MessageSource::Register(register) => {
                let (value, from) = self.operand(stage, Operand::register(register))?;
                convert(stage.builder, value, from, Rep::Word).ok()?
            }
            MessageSource::Empty => plan.empty?,
        };
        plan.write(stage.builder, record, word);
        Some(())
    }

    /// The word a receiver passes as `this`: a register's or a constructed record under its `Passable`, the frame's `this`,
    /// or the absent word.
    fn receiving_word(
        &mut self,
        stage: &mut Emit<'_, '_>,
        receiving: Receiving,
    ) -> Option<ir::Value> {
        match receiving {
            Receiving::Register(register, passable) => {
                self.passed_word(stage, register, Rep::Word, passable)
            }
            Receiving::Record(word, passable) => {
                Some(self.plans.passable.mint(passable).carry(word).into_word())
            }
            Receiving::This => self.homes.this(stage.builder),
            Receiving::Absent => Some(closed_code::absent(
                stage.builder,
                staged::closed_numbers::Absent::Undefined,
            )),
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
        register: Register,
        rep: Rep,
        passable: Ticket<Passable>,
    ) -> Option<ir::Value> {
        let (value, from) = self.operand(stage, Operand::register(register))?;
        let word = convert(stage.builder, value, from, rep).ok()?;
        Some(self.plans.passable.mint(passable).carry(word).into_word())
    }
}

/// The callee a direct call names, with the signature its words are passed under.
fn callee_of(call: &DirectCall) -> Callee<'_> {
    Callee {
        number: call.number,
        params: &call.params,
        returns: &call.returns,
        return_rep: call.return_rep,
        noreturn: call.noreturn,
    }
}
