//! A `throw` a handler of its own function covers, as the catch's jump in native code: the thrown
//! value goes to the handler's register and control to the handler's block, which is what
//! `Vm::exception_handler_target` does for a thrown value, so the interpreter never re-executes
//! the `throw` to find the handler. A `throw` no handler takes this way is `steps::lowering`'s
//! raising step.
use super::*;
use quench_facts::thrown::{Binding, Caught, Thrown};
use quench_runtime::bytecode::{Function, ThrownValueSlot};
use quench_runtime::staged::proofs::ClosedRep;

/// The representation lattice the binding rule reads: the closed path's `ClosedRep` and the u-jit's `Rep`. The rule
/// names the word a word binding holds (`WORD`, which a mixed Number is boxed into) and which representations hold a
/// Number unboxed (`unboxed_number`, the int32 or binary64 a Number binding names).
pub trait BindRep: Copy + PartialEq {
    /// The word representation: what a word binding holds, and what a Number mixed with another kind is boxed into.
    const WORD: Self;
    /// Whether the representation holds a Number unboxed, as its int32 or binary64.
    fn unboxed_number(self) -> bool;
}

impl BindRep for ClosedRep {
    const WORD: Self = ClosedRep::Word;

    fn unboxed_number(self) -> bool {
        matches!(self, ClosedRep::Int32 | ClosedRep::Float64)
    }
}

impl BindRep for Rep {
    const WORD: Self = Rep::Tagged;

    fn unboxed_number(self) -> bool {
        matches!(self, Rep::Int32 | Rep::Float64)
    }
}

/// How a handler binds its thrown word into its register: as one representation, or, where a Number mixes with another
/// kind, as the word a word home holds (`Mixed`, the payload's kind deciding how the Number is boxed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound<R: BindRep = ClosedRep> {
    Rep(R),
    Mixed,
}

impl<R: BindRep> Bound<R> {
    /// The representation the handler's register holds.
    pub fn rep(self) -> R {
        match self {
            Self::Rep(rep) => rep,
            Self::Mixed => R::WORD,
        }
    }
}

/// The binding rule both the u-jit's throws and the closed path's catches follow: how a handler binds its thrown word,
/// from the kinds its throws carry (`caught`: the u-jit's throw operand (`thrown_kinds`), or the solve's
/// `Proofs::caught_at`) and the representation its register holds at the handler (`held`). A word binds as it is. A
/// Number binds its binary64, as the int32 or binary64 `held` names. A Number with another kind binds the word a word
/// home holds. `Err` names the binding that `held` refuses.
pub fn bound<R: BindRep>(caught: Caught, held: Option<R>) -> Result<Bound<R>, Binding> {
    let binding = caught.binding();
    match (binding, held) {
        (Binding::Word, _) => Ok(Bound::Rep(R::WORD)),
        (Binding::Number, Some(rep)) if rep.unboxed_number() => Ok(Bound::Rep(rep)),
        (Binding::Number | Binding::Mixed, Some(rep)) if rep == R::WORD => Ok(Bound::Mixed),
        _ => Err(binding),
    }
}

/// The kinds a thrown operand carries, as the u-jit's throw sites know them: a Number constant, or a register whose home
/// holds a Number unboxed (a pin or an int slot), is a Number; any other register is a value of any kind.
fn thrown_kinds(homes: &Homes, thrown: Option<Source>) -> Caught {
    match thrown {
        Some(Source::Constant(_)) => Caught::of(Thrown::Number),
        Some(Source::Register(register)) if holds_number(homes.place(register)) => Caught::of(Thrown::Number),
        _ => Caught::ALL,
    }
}

/// The representation a register holds at its home: an unboxed Number's pin or int slot, or a boxed word. A constant
/// home is no register's.
fn home_rep(place: Place) -> Option<Rep> {
    match place {
        Place::Pin(_) | Place::MemInt => Some(Rep::Int32),
        Place::PinF(_) => Some(Rep::Float64),
        Place::Mem => Some(Rep::Tagged),
        Place::Imm | Place::Const => None,
    }
}

/// Whether the u-jit's catch of the thrown operand `thrown` into the handler register at `slot` binds as the shared rule
/// names (`bound`): the representation the rule binds is the one the handler's home holds. A catch that does not is
/// raised instead (`steps::plan_catch`), so the interpreter binds it at the record.
pub fn binds_as_held(homes: &Homes, thrown: Option<Source>, slot: Register) -> bool {
    let held = home_rep(homes.place(slot));
    matches!(bound(thrown_kinds(homes, thrown), held), Ok(rule) if held == Some(rule.rep()))
}

/// Whether the exceptions of `function` reach its handlers by the interpreter's unwinding rule
/// alone: a generator, an async function and a dynamic scope have state only its own unwinding
/// settles.
fn unwinds_to_handlers(function: &Function) -> bool {
    !(function.kind.is_generator()
        || function.kind.is_async()
        || function.has_dynamic_scope_access())
}

/// The row of the plain `throw` at `pc` whose handler the function's code can jump to: the handler
/// opens after the `throw` with no `with` scope to unwind, and its binding, if any, is a register of
/// the activation (a local needs the binding rules, which only the interpreter makes). A catch that
/// binds nothing is the jump; one that binds is the `Step::Catch` row, which moves the thrown value
/// first. `None` for any other `throw`, which raises (`Step::Throw`).
pub fn caught(
    function: &Function,
    (pc, registers): (u32, Register),
    instruction: WideInstruction,
) -> Option<Decoded> {
    if instruction.result_flags() != 0
        || instruction.register_a() >= registers
        || !unwinds_to_handlers(function)
    {
        return None;
    }
    let handler = function
        .handler_at(pc)
        .filter(|handler| handler.with_depth == 0 && handler.target > pc)?;
    match handler.slot {
        None => Some(Decoded::number(
            Kind::Jump,
            None,
            None,
            None,
            Some(handler.target),
        )),
        Some(ThrownValueSlot::Register(slot)) if slot < registers => Some(Decoded {
            a: Some(Source::Register(instruction.register_a())),
            target: Some(handler.target),
            ..Decoded::step(Step::Catch, Some(slot))
        }),
        Some(ThrownValueSlot::Register(_) | ThrownValueSlot::Local(_)) => None,
    }
}
