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

/// Compiles every function of `program` up front, as the tests that execute released programs expect.
fn released(program: ResidualProgram) -> ResidualProgram {
    program.compile_released();
    program
}

/// A released program whose `callMethod` calls `method` through a `CallMethod` site.
fn method_call_program(program: ResidualProgram) -> ResidualProgram {
    let program = released(method_cache_program(program));
    assert!(
        !program.method_sites.is_empty(),
        "test must exercise CallMethod"
    );
    program
}

/// Runs `source` after `prepare` in both engine modes, checks the printed lines, and runs
/// `check` on the specialized VM and its program.
fn assert_output_in_both_modes(
    source: &str,
    name: &str,
    prepare: fn(ResidualProgram) -> ResidualProgram,
    expected: &[&str],
    check: impl Fn(&mut Vm, &ResidualProgram),
) {
    for (mode, compile) in [
        (crate::vm::static_atoms::static_atom!("specialized"), Engine::specialize as fn(Atom, &str) -> _),
        (crate::vm::static_atoms::static_atom!("unspecialized"), Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = prepare(compile(source, name).unwrap());
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{mode}");

        if vm.specialized {
            check(&mut vm, &program);
        }
    }
}

/// Asserts that no field cache entry for `name` recorded a receiver, so reads of it all took
/// the generic path.
fn assert_field_reads_generic(vm: &mut Vm, program: &ResidualProgram, name: &str, message: &str) {
    let atom = vm.intern_atom(name);
    assert!(
        field_cache_entries(vm, program, atom)
            .iter()
            .all(|entry| entry.receiver == NO_FIELD_RECEIVER),
        "{message}"
    );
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
