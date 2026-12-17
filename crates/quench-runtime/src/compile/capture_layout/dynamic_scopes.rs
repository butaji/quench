use super::*;
use crate::bytecode::dynamic_scopes::DynamicScopes;

pub(super) fn ancestor(
    functions: &[FunctionFacts],
    mut function: usize,
    distance: usize,
) -> Option<usize> {
    for _ in 0..distance {
        function = functions.get(function)?.parent? as usize;
    }
    Some(function)
}

/// Resolve recorded facts even when the function body has been released.
pub(in crate::compile) fn scopes(
    facts: &[FunctionFacts],
) -> DynamicScopes<impl Fn(usize) -> Option<usize> + '_> {
    DynamicScopes::derive(
        facts.len(),
        |id| facts[id].parent.map(|parent| parent as usize),
        |id| facts[id].binding_sites,
        |id| facts[id].dynamic_access || facts[id].contains_with,
    )
}
