//! Dropping the definitions nothing reaches: once leaves are spliced into their callers (`leaves`) and identical
//! bodies folded (`fold`), a definition that only those calls named is dead weight in the object. Reached are the
//! entry, the coded functions, the functions a data record addresses, and every function a reached body calls or
//! addresses; an unreached definition becomes an import of its own name, which nothing references, as a folded one is
//! declared (`declaration`).
use super::{NATIVE_FUNCTION_NAMESPACE, NativeData, NativeFunction};
use cranelift_codegen::ir;
use cranelift_codegen::ir::instructions::CallInfo;
use quench_runtime::bitset::BitSet;

/// Turns each definition of `functions` that neither the roots nor a reached body names (module docs) into an import.
pub(super) fn prune(functions: &mut [NativeFunction], data: &[NativeData]) {
    let roots = functions
        .iter()
        .enumerate()
        .filter(|(_, function)| match function {
            NativeFunction::Definition { name, .. } => name == super::fold::ENTRY_SYMBOL,
            NativeFunction::Code(_) => true,
            NativeFunction::Import { .. } => false,
        })
        .map(|(at, _)| at as u32);
    let addressed = data.iter().flat_map(|record| &record.function_addresses).map(|address| address.function);
    let mut work: Vec<u32> = roots.chain(addressed).collect();
    let mut reached = BitSet::new(functions.len());
    while let Some(at) = work.pop() {
        // A name past the declarations stays as it is, for the reference check to report (`check_native_references`).
        if reached.checked_insert(at as usize) == Some(true) {
            work.extend(named(&functions[at as usize]));
        }
    }
    for (at, function) in functions.iter_mut().enumerate() {
        if let (NativeFunction::Definition { name, function: body }, false) = (&*function, reached.contains(at)) {
            let (name, signature) = (name.clone(), body.signature.clone());
            *function = NativeFunction::Import { name, signature };
        }
    }
}

/// The declaration indices of the functions `function` calls or addresses.
fn named(function: &NativeFunction) -> Vec<u32> {
    match function {
        NativeFunction::Definition { function, .. } => function
            .layout
            .blocks()
            .flat_map(|block| function.layout.block_insts(block))
            .filter_map(|inst| referenced(function, inst))
            .filter_map(|callee| match &function.dfg.ext_funcs[callee].name {
                ir::ExternalName::User(name) => Some(&function.params.user_named_funcs()[*name]),
                _ => None,
            })
            .filter(|name| name.namespace == NATIVE_FUNCTION_NAMESPACE)
            .map(|name| name.index)
            .collect(),
        NativeFunction::Code(code) => code
            .relocations
            .iter()
            .filter(|reloc| reloc.namespace == NATIVE_FUNCTION_NAMESPACE)
            .map(|reloc| reloc.index)
            .collect(),
        NativeFunction::Import { .. } => Vec::new(),
    }
}

/// The function `inst` of `function` calls directly or takes the address of.
fn referenced(function: &ir::Function, inst: ir::Inst) -> Option<ir::FuncRef> {
    let data = &function.dfg.insts[inst];
    if let ir::InstructionData::FuncAddr { func_ref, .. } = data {
        return Some(*func_ref);
    }
    match data.analyze_call(&function.dfg.value_lists, &function.dfg.exception_tables) {
        CallInfo::Direct(callee, _) | CallInfo::DirectWithSig(callee, _, _) => Some(callee),
        _ => None,
    }
}
