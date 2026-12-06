use super::wtf16::JsString;
use super::{
    CallContext, CallTarget, IteratorRealmPrototypes, JsError, MethodCache, NO_FIELD_HOLDER,
    Native, TypedArrayKind, Vm, activation::Completion, activation::Continuation,
    regexp::RegExpIntrinsics,
};
use crate::ext_traits::*;
use crate::test_oracle::{Expect, Tier, assert_outcomes_agree_after, assert_tier_agrees};
use quench_runtime::test_host::TestHost;
use quench_runtime::vm::tier_events::Event;
use quench_runtime::{Engine, Value};
use std::cell::RefCell;
use std::rc::Rc;
mod lane_sources;
use lane_sources::*;
mod array_callback_iterations;
mod array_iterator_roots;
mod array_method_sites;
mod array_reduction_roots;
mod array_store_semantics;
mod async_activation_roots;
mod bound_function_roots;
mod calls_and_call_sites;
mod cell_entered_and_streamed;
mod closure_identity_roots;
mod coercion_and_instanceof_roots;
mod collection_roots;
mod constructor_roots;
mod default_osr_and_loops;
mod definition_batch_roots;
mod definition_record_roots;
mod diagnostics;
mod dynamic_import_and_generators;
mod enumeration_roots;
mod eval_and_scripts;
mod gc_survivor_roots;
mod global_bindings;
mod inherited_and_accessor_caches;
mod integrity_and_builder_roots;
mod intl_collator_roots;
mod intl_format_roots;
mod intl_locale_roots;
mod intrinsic_constructors;
mod iterator_close_roots;
mod js_jit_compilation;
mod js_jit_promotion;
mod json_and_error_roots;
mod json_roots;
mod lane_body_calls;
mod lane_closure_bindings;
mod lane_construction_bodies;
mod lane_construction_layouts;
mod lane_construction_plans;
mod lane_element_stores;
mod lane_equality_decisions;
mod lane_field_reads;
mod lane_field_stores;
mod lane_int32_bitwise;
mod lane_leaf_calls;
mod lane_learned_receivers;
mod lane_loop_records;
mod lane_number_relations;
mod lane_private_and_classes;
mod lane_static_and_length_reads;
mod lane_typed_views;
mod lexical_binding_scopes;
mod loop_iteration_bindings;
mod method_site_caches;
mod minor_collection_roots;
mod numbers_and_wrapping;
mod object_property_semantics;
mod osr_array_growth;
mod osr_array_indexing;
mod osr_array_reads;
mod osr_branch_truthiness;
mod osr_call_inlining;
mod osr_captured_callees;
mod osr_equality_branches;
mod osr_exit_states;
mod osr_field_receivers;
mod osr_field_stores;
mod osr_loop_state;
mod osr_number_conversions;
mod promise_job_order;
mod promise_record_roots;
mod property_copy_roots;
mod proxy_introspection_roots;
mod proxy_mutation_roots;
mod proxy_presence_and_revocation;
mod proxy_set_and_own_key_roots;
mod realm_intrinsic_registries;
mod regexp_construction_roots;
mod regexp_literal_sites;
mod regexp_match_roots;
mod regexp_replace_split_roots;
mod register_frame_roots;
mod shape_dictionary;
mod shape_property_transitions;
mod shape_prototype_chains;
mod shape_typed_and_private;
mod spread_and_environment_values;
mod string_match_roots;
mod string_raw_roots;
mod string_replace_split_roots;
mod string_values;
mod typed_array_roots;
mod weak_and_host_roots;

#[path = "forced_deopt_corpus_tests.rs"]
mod forced_deopt_corpus_tests;
#[path = "forced_deopt_tests.rs"]
mod forced_deopt_tests;
#[cfg(target_os = "linux")]
#[path = "no_rwx_tests.rs"]
mod no_rwx_tests;
#[path = "osr_retirement_tests.rs"]
mod osr_retirement_tests;

#[cfg(not(quench_profiled))]
/// The OSR diagnostics of the lane view of function `function` of `vm`'s main program.
fn main_osr(vm: &Vm, function: usize) -> quench_runtime::vm::engine_types::OsrDiagnostics {
    let views = vm
        .programs
        .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
        .expect("main program lane views");
    views
        .get(function)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .expect("hot caller loop lane view")
        .osr_diagnostics()
}

#[cfg(not(quench_profiled))]
/// The index of the function named `name` in `program`.
pub(in crate::core_tests::vm) fn function_named(
    program: &quench_runtime::ResidualProgram,
    name: &str,
) -> usize {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap()
}

fn global_text(source: &str, name: &str) -> String {
    global_text_under(quench_runtime::MemoryPolicy::default(), source, name)
}

fn global_text_under(policy: quench_runtime::MemoryPolicy, source: &str, name: &str) -> String {
    let program = Engine::specialize(source, "global-text.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.set_memory_policy(policy);
    vm.execute(&program).unwrap();
    let name = vm.intern_atom(name);
    let value = vm.own_property(vm.core.realm.globals, name).unwrap();
    vm.to_string(&program, value).unwrap()
}

/// A method cache entry of `atom` at shape `shape`.
fn method_entry_for_test(shape: u32, atom: quench_runtime::bytecode::Atom) -> MethodCache {
    MethodCache {
        shape,
        atom,
        proto: quench_runtime::Value::NULL,
        callee: quench_runtime::Value::NULL,
        guard: super::EMPTY_METHOD_GUARD,
        target: Some(CallTarget::User(
            quench_runtime::vm::program_store::ProgramId::MAIN,
            shape,
            quench_runtime::Value::NULL,
        )),
    }
}

fn pending_await_continuations(vm: &mut Vm) -> usize {
    let mut pending = 0;
    vm.core
        .heap
        .for_each_await_state(|state| pending += usize::from(state.holds_continuation()));
    pending
}

/// Runs `source` interpreted and compiled with lane bodies on (hot functions reach them through
/// the tier gate), and checks the named globals read alike: the program's own checks throw, and
/// its results agree across the two.
#[cfg(not(quench_profiled))]
fn assert_lane_matches_interpreter(source: &str, name: &str, globals: &[&str]) {
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(source, name)).unwrap();
    let read = |mode: quench_runtime::ExecutionMode| {
        let mut vm = Vm::new(TestHost::default().with_test262());
        vm.program_state.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        globals
            .iter()
            .map(|global| {
                let atom = vm.intern_atom(global);
                vm.own_property(vm.core.realm.globals, atom)
                    .map(|value| vm.to_string(&program, value).unwrap())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        read(quench_runtime::ExecutionMode::Compiled),
        read(quench_runtime::ExecutionMode::Interpreted),
        "{name}"
    );
}

/// Whether the private name `#label`, whose identity the VM interned once, belongs to a class
/// evaluated once (`PrivateClasses::unique_name`), so its warm sites answer from shapes alone.
fn private_name_unique(vm: &Vm, label: &str) -> bool {
    let suffix = format!(":{label}");
    let count = vm.atom_state.atom_text.len() + vm.atom_state.atom_sequence.appended_len();
    let names = (0..count as quench_runtime::bytecode::Atom)
        .filter(|atom| {
            let name = vm.atom_name(*atom);
            name.starts_with("\0quench:private:") && name.ends_with(&suffix)
        })
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 1, "one identity for #{label}");
    vm.shape_proofs.private_classes.unique_name(names[0])
}

/// Asserts that the lane body of `drive`, run in `vm`, never left at a method call.
#[cfg(not(quench_profiled))]
fn assert_drive_leaves_no_method_call(
    vm: &Vm,
    program: &quench_runtime::ResidualProgram,
    drive: usize,
) {
    let view = vm
        .programs
        .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
        .unwrap()
        .get(drive)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .unwrap();
    let op_at = |function: u32, pc: u32| {
        program
            .function(function as usize)
            .instructions()
            .nth(pc as usize)
            .map(|instruction| format!("{:?}", instruction.op()))
    };
    if let Some(report) = view
        .tier()
        .body_stats
        .report(0, view.body_state_in_lane(), &op_at)
    {
        assert!(
            !report.contains("CallMethod") && !report.contains("CallThisMethod"),
            "no leave at a method call: {report}"
        );
    }
}

/// The osr diagnostics of function `name` after `source` runs compiled under every memory
/// policy that compiles loops, with the printed output each policy must give.
fn compiled_loop_diagnostics(
    source: &str,
    file: &str,
    name: &str,
    expected: &[&str],
) -> Vec<(
    quench_runtime::MemoryPolicy,
    quench_runtime::vm::engine_types::OsrDiagnostics,
)> {
    let program = Engine::specialize(source, file).unwrap();
    let function_id = function_named(&program, name);
    let mut diagnostics = Vec::new();
    for policy in quench_runtime::MemoryPolicy::ALL
        .into_iter()
        .filter(|policy| crate::compiled::loop_tier_compiles(*policy))
    {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.program_state.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{policy:?}");
        let views = compiled
            .programs
            .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
            .expect("main program lane views");
        diagnostics.push((
            policy,
            views
                .get(function_id)
                .and_then(quench_runtime::vm::program_store::derived_lane_view)
                .expect("the function's lane view")
                .osr_diagnostics(),
        ));
    }
    diagnostics
}

/// Runs `source` and returns what it printed, with the collections its run made.
fn leaf_call_output(source: &str, name: &str) -> (Vec<String>, u64) {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, name).unwrap();
    let epoch = vm.core.heap.collection_epoch();
    vm.execute(&program).unwrap();
    let collections = vm.core.heap.collection_epoch() - epoch;
    let printed = output.borrow().clone();
    (printed, collections)
}

/// Runs `source` interpreted and compiled and requires the same answer, which the interpreter
/// leaves in `globalThis.answer`.
fn assert_cell_crossings_match(source: &str) {
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert!(run.outcome.answer.is_some(), "the source leaves its answer");
}
