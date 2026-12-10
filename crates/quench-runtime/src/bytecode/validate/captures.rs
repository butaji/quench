//! Whether a function's captured environment, activation splits, closures and `arguments` object
//! admit the selective capture layout it was compiled to.

use super::*;

/// Whether every local the runtime resolves by name lives in the environment: each local atom is a
/// static name, and the locals that need the environment are captured.
pub(super) fn local_atoms_are_static(
    function: &super::super::Function,
    atoms: &super::super::AtomTable,
    captured: &[u16],
) -> bool {
    function.local_atoms.len() == usize::from(function.locals)
        && function.local_atoms.iter().enumerate().all(|(slot, atom)| {
            usize::try_from(*atom).is_ok_and(|atom| {
                atom < atoms.len()
                    && (!super::super::local_name_requires_environment(&atoms[atom])
                        || u16::try_from(slot)
                            .is_ok_and(|slot| captured.binary_search(&slot).is_ok()))
            })
        })
}

/// Whether the activation of a function splits: a module body (`module_body` given: its link plan
/// and imports) splits whether or not it makes closures, keeping its module-scope bindings in the
/// module environment; a Script's or eval's root without dynamic name resolution splits keeping its
/// global declarations in its environment; a nested function splits only around closures.
pub(super) fn activation_splits(
    function: &super::super::Function,
    index: usize,
    module_body: Option<(
        &super::super::ModuleLinkPlan,
        &[super::super::ModuleImportBinding],
    )>,
    script_root: Option<bool>,
    atoms: &super::super::AtomTable,
    has_closure: bool,
    captured: &[u16],
) -> bool {
    if let Some(eval) = script_root {
        !function.has_dynamic_scope_access()
            && function.binding_sites.is_empty()
            && function
                .global_declaration_slots(eval)
                .all(|slot| captured.binary_search(&slot).is_ok())
    } else if let Some((plan, imports)) = module_body {
        function
            .module_environment_slots(plan, imports, |atom| {
                usize::try_from(atom)
                    .ok()
                    .filter(|atom| *atom < atoms.len())
                    .map(|atom| &atoms[atom])
            })
            .all(|slot| captured.binary_search(&slot).is_ok())
    } else {
        index != 0 && function.parent.is_some() && has_closure
    }
}

pub(super) fn selective_capture_layout_is_eligible(
    function: &super::super::Function,
    index: usize,
    module_body: Option<(
        &super::super::ModuleLinkPlan,
        &[super::super::ModuleImportBinding],
    )>,
    script_root: Option<bool>,
    atoms: &super::super::AtomTable,
) -> bool {
    let has_closure = makes_any_closure(function);
    let captured = function
        .selective_capture_slots
        .as_deref()
        .unwrap_or_default();
    let local_atoms_are_static = local_atoms_are_static(function, atoms, captured);
    let mapped_arguments_are_captured = mapped_arguments_are_captured(function, captured);

    let activation_splits = activation_splits(
        function,
        index,
        module_body,
        script_root,
        atoms,
        has_closure,
        captured,
    );
    activation_splits
        && !function.is_async
        && !function.is_generator
        && function.construction_is_private()
        // The compiler splits a rest list that binds directly and a list binding its names
        // apart too (`selective_layout_is_safe`).
        && function.arguments_own_their_slots(|atom| atoms.get(atom))
        && local_atoms_are_static
        && mapped_arguments_are_captured
}

/// Whether any instruction of `function`, wide or not, makes a closure. // AUDIT(TOD-2540 #16) open work order (do it, then delete this comment; never delete it unfixed): Delete this twin of any_makes_closure; use the shared lazy Function::makes_closure() instead of rescanning code and wide.
#[inline]
pub(super) fn makes_any_closure(function: &super::super::Function) -> bool {
    function
        .code
        .iter()
        .filter_map(|packed| instruction_at(function, *packed))
        .chain(function.wide.iter().copied())
        .any(|instruction| instruction.op().makes_closure())
}

/// A mapped `arguments` object shares the captured parameters, so it lives in the environment
/// with them; a body that keeps no `arguments` binding maps nothing.
pub(super) fn mapped_arguments_are_captured(
    function: &super::super::Function,
    captured: &[u16],
) -> bool {
    let mapped_parameter_is_captured = function.arguments_alias_parameters()
        && captured.iter().any(|slot| *slot < function.params);
    !mapped_parameter_is_captured
        || function
            .arguments_slot
            .is_none_or(|slot| captured.binary_search(&slot).is_ok())
}
