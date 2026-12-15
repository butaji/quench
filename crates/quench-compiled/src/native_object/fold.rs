//! Identical code folding (`gold --icf`, over IR rather than sections): definitions whose bodies are the same, each
//! callee named up to the same equivalence, are one function, compiled once and declared under the first one's
//! symbol. A specializer's copies of one function often settle on the same facts (navier-stokes, 2026-12-05: four
//! copies of one solver and three of another, 13.4 of its 41.5 KB of code). The equivalence is the coarsest partition
//! that agrees with the Cranelift stencils and their data symbols. It starts with function targets left out and
//! splits a class wherever its members' callees fall in different classes, until no class splits (Hopcroft-style
//! refinement), so mutually recursive copies fold together.
use super::{NATIVE_FUNCTION_NAMESPACE, NativeFunction, Temperature};
use quench_emit::codegen::ir;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// The symbol the C run time enters by name: its definition is kept under its own name.
const ENTRY_SYMBOL: &str = "main";

/// CLIF prints function-local symbol indices. The same index can refer to
/// different data in different bodies. Only function targets are abstracted
/// here, keeping their positions for the call-graph refinement below.
fn bindings(function: &ir::Function) -> impl Iterator<Item = Option<&ir::UserExternalName>> {
    function
        .params
        .user_named_funcs()
        .values()
        .map(|name| (name.namespace != NATIVE_FUNCTION_NAMESPACE).then_some(name))
}

fn fingerprint(function: &ir::Function, temperature: Temperature) -> u64 {
    let mut hash = rustc_hash::FxHasher::default();
    function.stencil.hash(&mut hash);
    temperature.hash(&mut hash);
    for binding in bindings(function) {
        binding.hash(&mut hash);
    }
    hash.finish()
}

/// A hash selects candidates only. Exact structural equality, the same temperature and matching external
/// bindings are required before two definitions share a class: a body folds into one compiled at its temperature.
fn initial(functions: &[NativeFunction]) -> Vec<usize> {
    type Bucket<'a> = smallvec::SmallVec<[(usize, &'a ir::Function, Temperature); 1]>;
    let mut candidates = HashMap::new();
    functions
        .iter()
        .enumerate()
        .map(|(index, definition)| {
            let NativeFunction::Definition { name, function, temperature } = definition else {
                return index;
            };
            if name == ENTRY_SYMBOL {
                return index;
            }
            let bucket = candidates
                .entry(fingerprint(function, *temperature))
                .or_insert_with(Bucket::new);
            for &(at, other, other_temperature) in bucket.iter() {
                if other_temperature == *temperature
                    && function.stencil == other.stencil
                    && bindings(function).eq(bindings(other))
                {
                    return at;
                }
            }
            bucket.push((index, function, *temperature));
            index
        })
        .collect()
}

/// Folds `functions`: each callee a definition or code names becomes its representative, so no call or address
/// names a folded definition. Each declaration's representative, by declaration index.
#[quench_macros::test_visible]
pub(super) fn fold(functions: &mut [NativeFunction]) -> Vec<usize> {
    let representatives = representatives(functions);
    if representatives.iter().copied().eq(0..functions.len()) {
        return representatives;
    }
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

/// Split a class wherever its members' callees fall in different classes.
fn refined(functions: &[NativeFunction], class: &[usize]) -> Vec<usize> {
    let mut first: HashMap<(usize, Vec<usize>), usize> = HashMap::new();
    functions
        .iter()
        .enumerate()
        .map(|(at, definition)| {
            let NativeFunction::Definition { function, .. } = definition else {
                return at;
            };
            let classes: Vec<_> = super::leaves::targets(function)
                .map(|callee| class.get(callee).copied().unwrap_or(callee))
                .collect();
            if classes.is_empty() {
                return class[at];
            }
            *first.entry((class[at], classes)).or_insert(at)
        })
        .collect()
}

fn representatives(functions: &[NativeFunction]) -> Vec<usize> {
    let mut class = initial(functions);
    if class.iter().copied().eq(0..functions.len()) {
        return class;
    }
    loop {
        let next = refined(functions, &class);
        if next == class {
            return class;
        }
        class = next;
    }
}
