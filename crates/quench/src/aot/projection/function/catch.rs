//! The handlers of a function's try regions, realized as catch blocks: a call or throw inside a region is a protected
//! call (`Builder::call_protected`), whose exception edge enters the region's catch block with the thrown word and its
//! kind. The unwinder (`aot::unwind`) resumes there with both in the two payload registers. The catch block binds the
//! word to the handler's register and continues at the handler's target. How the word binds is the shared rule of the
//! u-jit's throws (`throws::bound`), fed the solve's kinds that enter the handler (`Proofs::caught_at`), and the payload
//! is written through the register's home with the shared conversion (`closed::payload`); this file only wires blocks.
//!
//! A `finally` needs no completion-kind dispatch: the compiler emits its body as copies (`try_statement.rs`), one on
//! normal fallthrough, one at the catch-all target that rethrows the error local, and one inline before each abrupt
//! exit. The only dynamic entry is a generator's `return()` resumed at a suspension (`resumed_by_suspension`).
use super::super::homes;
use super::super::module::Unit;
use super::super::refusal::{Missing, Refused};
use super::{Definer, proven};
use quench_compiled::compiled::base_region::throws::{self, Bound};
use quench_emit::EXCEPTION_PAYLOADS;
use quench_facts::thrown::Binding;
use quench_layers::engine::closed::{self, Rep};
use quench_layers::engine::closed_code::frontend::Builder;
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Handler, Register, ThrownValueSlot};
use quench_runtime::staged::proofs::Proofs;

/// Each handler of a function with its catch block, which takes the thrown word and its kind as its two parameters
/// (`EXCEPTION_PAYLOADS`).
pub(super) fn catch_blocks(
    builder: &mut Builder<'_>,
    handlers: &[Handler],
) -> Vec<(Handler, ir::Block)> {
    handlers
        .iter()
        .map(|&handler| {
            let block = builder.create_block();
            for _ in EXCEPTION_PAYLOADS.iter() {
                builder.append_block_param(block, types::I64);
            }
            (handler, block)
        })
        .collect()
}

/// Every handler's binding register holds the thrown payload, as the class `bound` names: a definition of that class,
/// so the register has its home. Returned as the closed facts' writers of their registers (`function/reps.rs`). The
/// solve's proof at the handler's target decides whether a catch may bind it (`Definer::bind_catch`).
pub(super) fn bind_reps(
    module: &Unit<'_>,
    index: u32,
    handlers: &[Handler],
) -> Result<Vec<(Register, Rep)>, Missing> {
    let mut bound_reps = Vec::new();
    for handler in handlers {
        if let Some(ThrownValueSlot::Register(register)) = handler.slot {
            let rep = proven(module, |proofs| bound(proofs, index, handler.target as usize, register))?.rep();
            bound_reps.push((register, rep));
        }
    }
    Ok(bound_reps)
}

/// How the handler at `target` binds its register `register` (`throws::bound`), from the kinds of the throws that enter
/// it (`Proofs::caught_at`) and the representation the solve proves the register holds there. A word binds whatever the
/// register holds, so that proof is not read for it.
fn bound(proofs: &Proofs<'_>, index: u32, target: usize, register: Register) -> Result<Bound, Missing> {
    let caught = proofs.caught_at(index, target);
    let held = match caught.binding() {
        Binding::Word => None,
        Binding::Number | Binding::Mixed => homes::proven_rep(proofs.rep_at(index, target, register))?,
    };
    throws::bound(caught, held).map_err(|binding| match binding {
        Binding::Mixed => Missing::MixedCatch,
        Binding::Word | Binding::Number => Missing::CatchBinding,
    })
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
            let &[word, kind] = self.builder.block_params(block) else {
                return Err(Missing::CatchBinding);
            };
            self.bind_catch(slot, target, word, kind)?;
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

    /// Stores the thrown `word`, of kind `kind`, in the handler's `slot` as the shared rule binds it: the payload's value
    /// and representation (`closed::payload`), written to the register's home. A local binding, a register the solve
    /// does not prove holds the binding's representation, or a payload no home takes refuses.
    fn bind_catch(
        &mut self,
        slot: ThrownValueSlot,
        target: usize,
        word: ir::Value,
        kind: ir::Value,
    ) -> Result<(), Missing> {
        let ThrownValueSlot::Register(register) = slot else {
            return Err(Missing::CatchBinding);
        };
        let index = self.index;
        let bound = self.proven(|proofs| bound(proofs, index, target, register))?;
        let held = self.proven(|proofs| homes::proven_rep(proofs.rep_at(index, target, register)))?;
        if held != Some(bound.rep()) {
            return Err(Missing::CatchBinding);
        }
        let (value, rep) = closed::payload(self.builder, word, kind, bound).ok_or(Missing::CatchBinding)?;
        self.bind_home(register, value, rep)
    }

    /// Writes `value` of representation `rep` to the register's home, as the frame's write does (`homes::define`, which
    /// converts it to the home's representation). A register with no home refuses.
    fn bind_home(&mut self, register: Register, value: ir::Value, rep: Rep) -> Result<(), Missing> {
        let vars = &self.vars[usize::from(register)];
        match homes::define(self.builder, vars, value, rep) {
            Ok(Some(_)) => Ok(()),
            _ => Err(Missing::CatchBinding),
        }
    }
}
