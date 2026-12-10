//! Which of a function's locals promote to registers: the slots its parameters, its hidden
//! argument slots and its function-scope bindings hold, less those a body's own names shadow.
use super::*;
use crate::bitset::BitSet;

/// Whether the body promotes only its parameters. A body that makes functions keeps its locals
/// for the capture layout to split (`capture_layout`, `frame_registers`), but a parameter none of
/// them names is the body's alone: it arrives in a register as in a body that makes none, where
/// the later passes, which leave parameters in their slots, would keep it in the frame. An async
/// or generator body keeps its whole frame for its closures (`capture_layout` splits none); a
/// suspension saves the frame's registers with its locals, so the others promote as usual.
pub(super) fn parameters_only_promotion(
    atoms: &CompilerAtoms,
    async_body: bool,
    facts: &early::FixedRegisterLocalFacts<'_>,
    own_arguments: Option<(bool, &[Atom])>,
) -> bool {
    !async_body
        && facts.makes_closures_only()
        && own_arguments.is_some_and(|(_, parameters)| {
            facts.closures_spare(parameters.iter().map(|atom| &atoms[*atom as usize]))
        })
}

/// The slots of `locals` that promote: the hidden argument slots that lead them under
/// `arguments_only`, the parameters' slots under `parameters_only`, else the function-scope
/// bindings' slots. Each atom counts at its latest slot.
pub(super) fn promotable_local_slots(
    atoms: &CompilerAtoms,
    locals: &[Atom],
    arguments_only: Option<usize>,
    parameters_only: bool,
    own_arguments: Option<(bool, &[Atom])>,
    arguments_atom: Atom,
    function_scope: &BitSet,
    lexical_atoms: &[Atom],
    self_binding_slot: Option<u16>,
) -> Vec<u16> {
    let promotes = |atom: Atom, slot: u16| {
        if let Some(arguments) = arguments_only {
            // The hidden argument slots lead the locals, one per parameter.
            usize::from(slot) < arguments
        } else if parameters_only {
            // A parameter's slot, of a name a parameter binds, is neither `arguments` nor the
            // self binding.
            usize::from(slot) < own_arguments.map_or(0, |(_, parameters)| parameters.len())
                && own_arguments.is_some_and(|(_, parameters)| parameters.contains(&atom))
                && atom != arguments_atom
                && self_binding_slot != Some(slot)
        } else {
            // A function-scope binding that the body's lexical names, its `arguments` and the
            // self binding do not shadow; a compiler-made name (`\0`-led) never promotes.
            function_scope.contains(atom as usize)
                && !lexical_atoms.contains(&atom)
                && atom != arguments_atom
                && self_binding_slot != Some(slot)
                && !atoms[atom as usize].starts_with('\0')
        }
    };
    latest_local_slots(locals)
        .into_iter()
        .filter_map(|(atom, slot)| promotes(atom, slot).then_some(slot))
        .collect()
}

/// The slot each atom of `locals` holds at its latest position: the pairs sorted by atom, latest
/// slot first, keep the first of each atom.
fn latest_local_slots(locals: &[Atom]) -> Vec<(Atom, u16)> {
    let mut latest: Vec<(Atom, u16)> = locals
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(slot, atom)| Some((atom, u16::try_from(slot).ok()?)))
        .collect();
    latest.sort_unstable_by(|(atom, slot), (other, other_slot)| {
        atom.cmp(other).then(other_slot.cmp(slot))
    });
    latest.dedup_by_key(|(atom, _)| *atom);
    latest
}
