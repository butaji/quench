use super::site_table::CacheSiteTable;
use super::*;
use crate::Engine;
use crate::bytecode::ReceiverPath;
use crate::test_host::TestHost;
use std::{cell::RefCell, rc::Rc};
mod accessor_and_closure_slots;
mod field_cache_sites;
mod field_census;
mod optional_method_calls;
mod prototype_chains;
mod reentry_fallbacks;
mod spread_sources;

/// Every entry the method-cache sites recorded.
fn method_cache_entries(vm: &Vm) -> Vec<MethodCache> {
    vm.method.caches.borrow().iter().flatten().cloned().collect()
}

fn field_cache_entries(vm: &Vm, program: &ResidualProgram, atom: Atom) -> Vec<FieldCache> {
    field_cache_sites(program, atom)
        .into_iter()
        .flat_map(|site| {
            let index = vm.field_cache_index(site);
            let primary = (index < vm.field.caches.len())
                .then(|| vm.field.caches.get(index))
                .filter(|entry| entry.receiver != NO_FIELD_RECEIVER);
            let table = (index < vm.field.megamorphic_indices.len())
                .then(|| vm.field.megamorphic_indices.get(index))
                .filter(|index| *index != NO_MEGAMORPHIC_FIELD)
                .and_then(|index| vm.field.megamorphic.get(index as usize));
            let entries = table.into_iter().flat_map(|table| {
                table.overflow.as_ref().map_or_else(
                    || table.entries[..usize::from(table.len)].to_vec(),
                    |overflow| overflow.values().copied().collect(),
                )
            });
            primary.into_iter().chain(entries)
        })
        .collect()
}

/// The cache sites of every `GetField` in `program` that reads `atom`.
fn field_cache_sites(program: &ResidualProgram, atom: Atom) -> Vec<u16> {
    let mut sites = Vec::new();
    for function in &program.functions {
        for instruction in &function.code {
            if instruction.op() != Op::GetField {
                continue;
            }
            match instruction.field_lookup() {
                Some(crate::bytecode::FieldLookup::Atom {
                    atom: field,
                    cache_site,
                    ..
                }) if field == atom => sites.push(cache_site),
                Some(crate::bytecode::FieldLookup::Site(index)) => {
                    let Some(site) = program.field_sites.get(index) else {
                        continue;
                    };
                    for (field, cache_site) in [Some(site.first), site.second].into_iter().flatten()
                    {
                        if field == atom {
                            sites.push(cache_site);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    sites
}

// Exercise the supported residual CallMethod opcode directly. Optional-call
// lowering now resolves the callee before arguments through GetField + Call.
/// A fresh method call site for `atom`, with its own cache site.
fn new_method_site(program: &mut ResidualProgram, atom: Atom) -> u32 {
    let cache = program.cache_sites.get();
    program
        .cache_sites
        .set(program.cache_sites.get().checked_add(1).unwrap());
    let site = program.method_sites.len() as u32;
    program.method_sites.push(crate::bytecode::MethodSite {
        atom,
        cache_site: cache,
        argument_start: 0,
        argument_count: 0,
        receiver_path: ReceiverPath::NONE,
    });
    site
}

fn method_cache_program(mut program: ResidualProgram) -> ResidualProgram {
    program.compile_released();
    let atom = program
        .atoms
        .iter()
        .position(|atom| atom == "method")
        .map(|index| Atom::from_raw(index as u32))
        .unwrap();
    let site = new_method_site(&mut program, atom);
    let function = program
        .functions
        .iter_mut()
        .find(|function| {
            function
                .name
                .is_some_and(|name| &program.atoms[name.index()] == "callMethod")
        })
        .unwrap();
    assert_eq!(function.params, 1);
    assert!(function.wide.is_empty());
    function.code = vec![
        crate::bytecode::Instr::new(Op::LoadLocal, 0, 0, 0, 0),
        crate::bytecode::Instr::new(Op::CallMethod, 1, 0, 0, site),
        crate::bytecode::Instr::new(Op::Return, 1, 0, 0, 0),
    ];
    function.local_registers = Default::default();
    function.parameter_end_pc = 0;
    function.source_positions = Default::default();
    mark_method_roots(&mut program);
    program.validate().unwrap();
    program
}

/// Marks the register roots of `program`, with its method sites as the method caches.
fn mark_method_roots(program: &mut ResidualProgram) {
    let methods = program
        .method_sites
        .iter()
        .map(|site| {
            (
                site.atom,
                site.cache_site,
                Vec::new(),
                site.receiver_path.get(),
            )
        })
        .collect::<Vec<_>>();
    crate::compile::liveness::mark_register_roots(
        program.functions.iter_mut().map(|function| &mut **function),
        methods.as_slice(),
        &program.field_sites,
        &program.superinstructions,
    );
}
