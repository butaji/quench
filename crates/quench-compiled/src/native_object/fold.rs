//! Identical code folding (`gold --icf`, over IR rather than sections): definitions whose bodies are the same, each
//! callee named up to the same equivalence, are one function, compiled once and declared under the first one's
//! symbol. A specializer's copies of one function often settle on the same facts (navier-stokes, 2026-12-05: four
//! copies of one solver and three of another, 13.4 of its 41.5 KB of code). The equivalence is the coarsest partition
//! that agrees with the bodies' text and is closed over callees: it starts from equal text with callees left out and
//! splits a class wherever its members' callees fall in different classes, until no class splits (Hopcroft-style
//! refinement), so mutually recursive copies fold together.
use super::{NATIVE_FUNCTION_NAMESPACE, NativeFunction};
use cranelift_codegen::ir;
use std::collections::HashMap;

/// The symbol the C run time enters by name: its definition is kept under its own name.
const ENTRY_SYMBOL: &str = "main";

/// A definition's counts of instructions, blocks and values, which identical bodies share: only definitions whose
/// counts another definition shares are printed (`shape`), the printing being the fold's cost.
fn counts(function: &NativeFunction) -> Option<(usize, usize, usize)> {
    match function {
        NativeFunction::Definition { name, function } if name != ENTRY_SYMBOL => Some((
            function.dfg.num_insts(),
            function.dfg.num_blocks(),
            function.dfg.num_values(),
        )),
        _ => None,
    }
}

/// A definition's body with its name and its callees left out (its text), and its callees in declaration order.
fn shape(function: &NativeFunction) -> Option<(String, Vec<u32>)> {
    let NativeFunction::Definition { function, .. } = function else {
        return None;
    };
    let mut body = function.clone();
    body.name = ir::UserFuncName::default();
    let mut callees = Vec::new();
    let names: Vec<_> = body
        .params
        .user_named_funcs()
        .iter()
        .map(|(at, name)| (at, name.clone()))
        .collect();
    for (at, mut name) in names {
        if name.namespace == NATIVE_FUNCTION_NAMESPACE {
            callees.push(name.index);
            name.index = 0;
            body.params.reset_user_func_name(at, name);
        }
    }
    Some((body.display().to_string(), callees))
}

/// Folds `functions`: each callee a definition or code names becomes its representative, so no call or address
/// names a folded definition. Each declaration's representative, by declaration index.
#[quench_macros::test_visible]
pub(super) fn fold(functions: &mut [NativeFunction]) -> Vec<usize> {
    let representatives = representatives(functions);
    // A name past the declarations stays as it is, for the reference check to report (`check_native_references`).
    let folded = |index: u32| {
        representatives
            .get(index as usize)
            .map_or(index, |at| *at as u32)
    };
    for function in functions.iter_mut() {
        match function {
            NativeFunction::Definition { function, .. } => {
                let names: Vec<_> = function
                    .params
                    .user_named_funcs()
                    .iter()
                    .map(|(at, name)| (at, name.clone()))
                    .collect();
                for (at, mut name) in names {
                    if name.namespace == NATIVE_FUNCTION_NAMESPACE {
                        name.index = folded(name.index);
                        function.params.reset_user_func_name(at, name);
                    }
                }
            }
            NativeFunction::Code(code) => code
                .relocations
                .iter_mut()
                .filter(|reloc| reloc.namespace == NATIVE_FUNCTION_NAMESPACE)
                .for_each(|reloc| reloc.index = folded(reloc.index)),
            NativeFunction::Import { .. } => {}
        }
    }
    representatives
}

/// Each definition's shape (`shape`), where another definition shares its counts (`counts`).
fn shapes(functions: &[NativeFunction]) -> Vec<Option<(String, Vec<u32>)>> {
    let counts: Vec<_> = functions.iter().map(counts).collect();
    let mut seen: HashMap<(usize, usize, usize), usize> = HashMap::new();
    counts
        .iter()
        .flatten()
        .for_each(|key| *seen.entry(*key).or_default() += 1);
    functions
        .iter()
        .zip(&counts)
        .map(|(function, key)| {
            key.filter(|key| seen[key] > 1)
                .and_then(|_| shape(function))
        })
        .collect()
}

/// Each declaration's class, named by its first member, split wherever members' callees fall in different classes.
fn refined(shapes: &[Option<(String, Vec<u32>)>], class: &[usize]) -> Vec<usize> {
    let mut first: HashMap<(usize, Vec<usize>), usize> = HashMap::new();
    (0..shapes.len())
        .map(|at| {
            let callees = shapes[at]
                .as_ref()
                .map_or(&[][..], |(_, callees)| &callees[..]);
            // A callee past the declarations is no class: the reference check reports it.
            let classes = callees
                .iter()
                .map(|callee| class.get(*callee as usize).copied().unwrap_or(usize::MAX));
            *first.entry((class[at], classes.collect())).or_insert(at)
        })
        .collect()
}

/// Each declaration's representative: the first definition in its class, or itself where it folds with none.
fn representatives(functions: &[NativeFunction]) -> Vec<usize> {
    let shapes = shapes(functions);
    let mut first: HashMap<&str, usize> = HashMap::new();
    let mut class: Vec<usize> = (0..functions.len())
        .map(|at| match &shapes[at] {
            Some((text, _)) => *first.entry(text.as_str()).or_insert(at),
            None => at,
        })
        .collect();
    loop {
        let next = refined(&shapes, &class);
        if next == class {
            return class;
        }
        class = next;
    }
}
