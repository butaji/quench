use super::*;
use crate::bitset::BitSet;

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

/// Functions whose name bindings a dynamic name lookup may consult: those enclosing dynamic
/// name resolution (`dynamic_scope_ancestors`), whose environments such a lookup walks, and
/// those it encloses, whose by-name loads no longer resolve statically.
/// `dynamic` is `dynamic_name_resolution` of `functions`.
pub(in crate::compile) fn dynamic_name_scopes(
    functions: &[FunctionFacts],
    dynamic: &[bool],
) -> Vec<bool> {
    let mut reachable = dynamic_scope_ancestors(functions, dynamic);
    for (id, consults_dynamic) in reachable.iter_mut().enumerate() {
        let mut current = Some(id);
        while let Some(function) = current {
            if dynamic[function] {
                *consults_dynamic = true;
                break;
            }
            current = functions[function].parent.map(|parent| parent as usize);
        }
    }
    reachable
}

/// Functions resolving names dynamically themselves: direct eval, by-name resolution, a
/// `with` statement, or an enclosing function's binding sites.
pub(in crate::compile) fn dynamic_name_resolution(functions: &[FunctionFacts]) -> Vec<bool> {
    let inherited_dynamic_scope = inherited_dynamic_scope(functions);
    functions
        .iter()
        .enumerate()
        .map(|(id, function)| {
            function.dynamic_access
                || inherited_dynamic_scope.contains(id)
                || function.contains_with
        })
        .collect()
}

/// Functions enclosing dynamic name resolution, including a `with` body's by-name
/// loads, which may denote any ancestor's binding and so need every ancestor's
/// locals in its environment.
pub(super) fn dynamic_scope_ancestors(functions: &[FunctionFacts], dynamic: &[bool]) -> Vec<bool> {
    let mut unsafe_layout = vec![false; functions.len()];
    for (id, &is_dynamic) in dynamic.iter().enumerate().take(functions.len()) {
        if !is_dynamic {
            continue;
        }
        let mut current = Some(id);
        while let Some(owner) = current {
            unsafe_layout[owner] = true;
            current = functions[owner].parent.map(|parent| parent as usize);
        }
    }
    unsafe_layout
}

pub(super) fn inherited_dynamic_scope(functions: &[FunctionFacts]) -> BitSet {
    let mut inherited = BitSet::new(functions.len());
    for (id, function) in functions.iter().enumerate() {
        let Some(parent) = function.parent.map(|parent| parent as usize) else {
            continue;
        };
        if inherited.contains(parent) || functions[parent].binding_sites {
            inherited.insert(id);
        }
    }
    inherited
}
