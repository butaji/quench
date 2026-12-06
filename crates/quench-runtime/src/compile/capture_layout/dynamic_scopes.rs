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
/// those it encloses, whose by-name loads no longer resolve statically. Every dynamic function
/// is among them. `dynamic` is `dynamic_name_resolution` of `functions`.
pub(in crate::compile) fn dynamic_name_scopes(
    functions: &[FunctionFacts],
    dynamic: &BitSet,
) -> BitSet {
    let ancestors = dynamic_scope_ancestors(functions, dynamic);
    BitSet::from_fn(functions.len(), |id| {
        ancestors.contains(id) || dynamic_at_or_above(functions, dynamic, id)
    })
}

/// Whether function `id` or one of its ancestors resolves names dynamically.
fn dynamic_at_or_above(functions: &[FunctionFacts], dynamic: &BitSet, id: usize) -> bool {
    let mut current = Some(id);
    while let Some(function) = current {
        if dynamic.contains(function) {
            return true;
        }
        current = functions[function].parent.map(|parent| parent as usize);
    }
    false
}

/// Functions resolving names dynamically themselves: direct eval, by-name resolution, a
/// `with` statement, or an enclosing function's binding sites.
pub(in crate::compile) fn dynamic_name_resolution(functions: &[FunctionFacts]) -> BitSet {
    let inherited_dynamic_scope = inherited_dynamic_scope(functions);
    BitSet::from_fn(functions.len(), |id| {
        let function = &functions[id];
        function.dynamic_access || inherited_dynamic_scope.contains(id) || function.contains_with
    })
}

/// Functions enclosing dynamic name resolution, including a `with` body's by-name
/// loads, which may denote any ancestor's binding and so need every ancestor's
/// locals in its environment.
pub(super) fn dynamic_scope_ancestors(functions: &[FunctionFacts], dynamic: &BitSet) -> BitSet {
    let mut unsafe_layout = BitSet::new(functions.len());
    for id in dynamic.iter() {
        let mut current = Some(id);
        while let Some(owner) = current {
            // An owner already marked had its ancestors marked by the walk that marked it.
            if !unsafe_layout.insert(owner) {
                break;
            }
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
