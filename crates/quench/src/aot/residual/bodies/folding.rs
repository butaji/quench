//! Each capture read a binding's constant folds to (`fold_capture`): the load of the constant that
//! `unfold::constant_capture` builds, where every store fills the binding with one int32 constant.
use super::super::heap;
use super::super::kinds::Val;
use super::*;

/// `instruction` of `function` as the constant load it is, where the binding it reads holds one int32 constant
/// (`unfold::constant_capture`); `None` where it does not fold.
pub(super) fn fold_capture(
    program: &mut ResidualProgram,
    analysis: &Analysis,
    function: u32,
    instruction: WideInstruction,
) -> Option<WideInstruction> {
    if !instruction.op().traits().has(Traits::CAPTURE_LOAD) {
        return None;
    }
    let scopes = heap::scopes(&analysis.facts, function, instruction.capture_depth());
    let kind = scopes.last().and_then(|scope| {
        analysis
            .facts
            .env
            .get(*scope as usize)?
            .get(usize::from(instruction.capture_slot()))
    });
    let Some(Val::Int(range)) = kind else {
        return None;
    };
    if range.min != range.max {
        return None;
    }
    let at = program.number_constant(range.min as f64)?;
    unfold::constant_capture(instruction, at)
}
