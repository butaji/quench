//! The handlers of a function's try regions, realized as catch blocks: a call or throw inside a region is a protected
//! call (`Builder::call_protected`), whose exception edge enters the region's catch block with the thrown word. The
//! unwinder (`aot::unwind`) resumes there with that word in the payload register. The catch block binds the word to
//! the handler's register and continues at the handler's target. A thrown Number is refused: its word is bits, and a
//! catch cannot tell it from a pointer, so the bound register would be read as the wrong class.
//!
//! A `finally` needs no completion-kind dispatch: the compiler emits its body as copies (`try_statement.rs`), one on
//! normal fallthrough, one at the catch-all target that rethrows the error local, and one inline before each abrupt
//! exit. The only dynamic entry is a generator's `return()` resumed at a suspension (`resumed_by_suspension`).
use super::super::homes::{self, Reps};
use super::super::refusal::{Missing, Refused};
use super::Definer;
use quench_layers::engine::closed::Rep;
use quench_layers::engine::closed_code::frontend::Builder;
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Handler, ThrownValueSlot};

/// The representation a catch binds its thrown word as: the word the unwinder passes.
const BOUND: Rep = Rep::Word;

/// Each handler of a function with its catch block, which takes the thrown word as its one parameter.
pub(super) fn catch_blocks(
    builder: &mut Builder<'_>,
    handlers: &[Handler],
) -> Vec<(Handler, ir::Block)> {
    handlers
        .iter()
        .map(|&handler| {
            let block = builder.create_block();
            builder.append_block_param(block, types::I64);
            (handler, block)
        })
        .collect()
}

/// Every handler's binding register holds the thrown word: a definition of the word class, so the register has its
/// home (`Reps`). The solve's proof at the handler's target decides whether a catch may bind it (`Definer::catch_body`).
pub(super) fn bind_reps(handlers: &[Handler], reps: &mut [Reps]) -> Result<(), Missing> {
    for handler in handlers {
        if let Some(ThrownValueSlot::Register(register)) = handler.slot {
            let at = usize::from(register);
            reps[at] = reps[at].with(Some(BOUND))?;
        }
    }
    Ok(())
}

impl Definer<'_, '_, '_> {
    /// The catch block of the handler covering row `pc`, the first one `Function::handler_at` names, so a call there
    /// resumes at the handler the interpreter would enter.
    pub(super) fn catch_at(&self, pc: usize) -> Option<ir::Block> {
        self.catches
            .iter()
            .find(|(handler, _)| pc >= handler.start as usize && pc < handler.end as usize)
            .map(|&(_, block)| block)
    }

    /// Defines every catch block: the thrown word bound to the handler's register, then on to its target. A handler
    /// no path reaches traps, as an unreached row does.
    pub(super) fn catch_bodies(&mut self) -> Result<(), Refused> {
        for (handler, block) in self.catches.clone() {
            self.builder.switch_to_block(block);
            self.catch_body(handler, block)?;
        }
        Ok(())
    }

    /// One catch block's body (`catch_bodies`).
    fn catch_body(&mut self, handler: Handler, block: ir::Block) -> Result<(), Missing> {
        let target = handler.target as usize;
        if handler.with_depth != 0 || self.resumed_by_suspension(handler) {
            return Err(Missing::Finally);
        }
        let Some(next) = self.blocks[target] else {
            if self.proven(|proofs| proofs.reached(self.index, target)) {
                return Err(Missing::CatchTarget);
            }
            code::unreachable(self.builder);
            return Ok(());
        };
        if let Some(slot) = handler.slot {
            let payload = self.builder.block_params(block)[0];
            self.bind_catch(slot, target, payload)?;
        }
        code::jump(self.builder, next, &[]);
        Ok(())
    }

    /// Whether a generator's `return()` can resume the handler's `finally` at its return path
    /// (`Handler::return_target`). The resume enters the path from a suspension inside the handler's range alone
    /// (`innermost_return_handler`), so a range with none reaches the path only by the body's own return jumps, which
    /// are ordinary control flow. An unreadable range refuses.
    fn resumed_by_suspension(&self, handler: Handler) -> bool {
        if handler.return_target.is_none() {
            return false;
        }
        let code = self.module.set.instructions(self.source);
        let range = handler.start as usize..handler.end as usize;
        code.get(range)
            .is_none_or(|row| row.iter().any(|instruction| instruction.op().suspends()))
    }

    /// Stores the thrown `payload` in the handler's `slot`, where the solve proves the register holds the word at the
    /// handler's target. A local binding, a binding the solve does not type as the word, or one with no home refuses.
    fn bind_catch(&mut self, slot: ThrownValueSlot, target: usize, payload: ir::Value) -> Result<(), Missing> {
        let ThrownValueSlot::Register(register) = slot else {
            return Err(Missing::CatchBinding);
        };
        let held = self.proven(|proofs| proofs.rep_at(self.index, target, register));
        if homes::proven_rep(held)? != Some(BOUND) {
            return Err(Missing::CatchBinding);
        }
        let vars = &self.vars[usize::from(register)];
        match homes::define(self.builder, vars, payload, BOUND) {
            Ok(Some(_)) => Ok(()),
            _ => Err(Missing::CatchBinding),
        }
    }
}
