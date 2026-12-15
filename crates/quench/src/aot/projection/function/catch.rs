//! The handlers of a function's try regions, realized as catch blocks: a call or throw inside a region is a protected
//! call (`Builder::call_protected`), whose exception edge enters the region's catch block with the thrown word and its
//! kind. The unwinder (`aot::unwind`) resumes there with both in the two payload registers. The catch block binds the
//! word to the handler's register and continues at the handler's target. What the word is comes from the solve's set of
//! the kinds that enter the handler (`Proofs::caught_at`, a `Caught`): a Number alone is the word's bits as a binary64
//! (`Binding::Number`); a set with no Number is the word as it is (`Binding::Word`); a Number with another kind
//! (`Binding::Mixed`) is bound as the word a word home holds, the Number boxed where the payload's kind says it is one.
//!
//! A `finally` needs no completion-kind dispatch: the compiler emits its body as copies (`try_statement.rs`), one on
//! normal fallthrough, one at the catch-all target that rethrows the error local, and one inline before each abrupt
//! exit. The only dynamic entry is a generator's `return()` resumed at a suspension (`resumed_by_suspension`).
use super::super::homes;
use super::super::module::Unit;
use super::super::refusal::{Missing, Refused};
use super::{Definer, proven};
use quench_emit::EXCEPTION_PAYLOADS;
use quench_layers::engine::closed::{Rep, convert};
use quench_layers::engine::closed_code::frontend::Builder;
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Handler, Register, ThrownValueSlot};
use quench_runtime::staged::proofs::Proofs;
use quench_facts::thrown::{Binding, Thrown};
use quench_runtime::staged::value;

/// The representation a catch binds its thrown word as when the thrown values are words: the word the unwinder passes.
const BOUND: Rep = Rep::Word;

/// How a handler binds its thrown word: as one closed representation, or, where a Number mixes with another kind, as
/// the word a word home holds, its Number boxed by the payload's kind (`Binding::Mixed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bound {
    Rep(Rep),
    Mixed,
}

impl Bound {
    /// The representation the handler's register holds.
    fn rep(self) -> Rep {
        match self {
            Self::Rep(rep) => rep,
            Self::Mixed => BOUND,
        }
    }
}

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

/// How the handler at `target` binds its register `register`, from the kinds of the throws that enter it. A Number alone
/// binds its binary64 (an int32 where the solve proves the register one). A Number with another kind binds the word of a
/// word home, which the solve must prove the register is; no closed home holds a Number-or-other kind otherwise, so
/// that refuses (`Missing::MixedCatch`).
fn bound(proofs: &Proofs<'_>, index: u32, target: usize, register: Register) -> Result<Bound, Missing> {
    match proofs.caught_at(index, target).binding() {
        Binding::Word => Ok(Bound::Rep(BOUND)),
        Binding::Number => match homes::proven_rep(proofs.rep_at(index, target, register))? {
            Some(rep @ (Rep::Int32 | Rep::Float64)) => Ok(Bound::Rep(rep)),
            _ => Err(Missing::CatchBinding),
        },
        Binding::Mixed => match homes::proven_rep(proofs.rep_at(index, target, register))? {
            Some(Rep::Word) => Ok(Bound::Mixed),
            _ => Err(Missing::MixedCatch),
        },
    }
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

    /// Stores the thrown `word`, of kind `kind`, in the handler's `slot` as `bound` names: a word as it is, a Number's
    /// bits read back as the binary64 (`number_from_bits`) and converted to the home the solve proves, or a mixed word
    /// whose kind selects its boxing (`mixed_word`). A local binding, a binding with no home, or a representation the
    /// conversion does not reach refuses.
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
        let rep = bound.rep();
        if held != Some(rep) {
            return Err(Missing::CatchBinding);
        }
        let value = match bound {
            Bound::Rep(Rep::Word) => word,
            Bound::Rep(number) => {
                let binary64 = code::number_from_bits(self.builder, word);
                convert(self.builder, binary64, Rep::Float64, number).map_err(|_| Missing::CatchBinding)?
            }
            Bound::Mixed => self.mixed_word(word, kind)?,
        };
        let vars = &self.vars[usize::from(register)];
        match homes::define(self.builder, vars, value, rep) {
            Ok(Some(_)) => Ok(()),
            _ => Err(Missing::CatchBinding),
        }
    }

    /// The word of a handler whose kinds mix a Number with another kind: where the payload's kind is the Number's
    /// (`Thrown::Number`), the Number's bits boxed as a word home holds them (`value::number_word`); else the word as it
    /// is. The two arms join on the word, which the handler binds.
    fn mixed_word(&mut self, word: ir::Value, kind: ir::Value) -> Result<ir::Value, Missing> {
        let number_kind = Thrown::Number.kind().ok_or(Missing::MixedCatch)?;
        let number = self.builder.create_block();
        let other = self.builder.create_block();
        let join = self.builder.create_block();
        let result = self.builder.append_block_param(join, types::I64);
        let is_number = code::word_is(self.builder, kind, i64::from(number_kind));
        code::branch(self.builder, is_number, number, other);
        self.builder.switch_to_block(number);
        let binary64 = code::number_from_bits(self.builder, word);
        let boxed = value::number_word(code::scalar_machine(self.builder), binary64);
        code::jump(self.builder, join, &[boxed]);
        self.builder.switch_to_block(other);
        code::jump(self.builder, join, &[word]);
        self.builder.switch_to_block(join);
        Ok(result)
    }
}
