use super::wtf16::JsString;
use super::{
    CallOrigin, CallTarget, IteratorRealmPrototypes, JsError, MethodCache, NO_FIELD_HOLDER, Native,
    TypedArrayKind, Vm, activation::Continuation, activation::Resumption, regexp::RegExpIntrinsics,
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
        .osr_diagnostics(&vm.specializations().borrow())
}

#[cfg(not(quench_profiled))]
pub(in crate::core_tests::vm) use quench_runtime::test_support::function_named;

fn global_text(source: &str, name: &str) -> String {
    global_text_under(quench_runtime::MemoryPolicy::default(), source, name)
}

fn global_text_under(policy: quench_runtime::MemoryPolicy, source: &str, name: &str) -> String {
    let program = Engine::specialize(source, "global-text.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.set_memory_policy(policy);
    vm.execute(&program).unwrap();
    let name = vm.intern_atom(name);
    let value = vm.own_property(vm.realm.globals, name).unwrap();
    vm.to_string(&program, value).unwrap()
}

/// Runs `source` interpreted and compiled, lane bodies on (hot functions reach them through the
/// tier gate), each in a fresh VM; returns what `read` takes from each VM once its run finishes.
fn run_in_both_modes<T>(source: &str, file: &str, read: impl Fn(&mut Vm) -> T) -> [T; 2] {
    let program = Engine::specialize(source, file).unwrap();
    [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ]
    .map(|mode| {
        let mut vm = Vm::new(TestHost::default());
        vm.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        read(&mut vm)
    })
}

/// The number each of the interpreted and the compiled runs of `source` (lane bodies on)
/// leaves in `globalThis.answer`.
fn answers_in_both_modes(source: &str, file: &str) -> [Option<f64>; 2] {
    run_in_both_modes(source, file, |vm| {
        let global = vm.realm.globals;
        let atom = vm.intern_atom("answer");
        vm.own_property(global, atom).and_then(Value::as_number)
    })
}

#[cfg(not(quench_profiled))]
/// Runs `source` interpreted, then compiled under every memory policy: each compiled run must
/// print what the interpreted run printed, and the interpreted run must print `expected`, when
/// one is given. Returns what the interpreted run printed.
fn assert_compiled_matches_interpreted(
    source: &str,
    file: &str,
    expected: Option<&[&str]>,
) -> Vec<String> {
    let program = Engine::specialize(source, file).unwrap();
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    if let Some(expected) = expected {
        assert_eq!(interpreted_output.borrow().as_slice(), expected);
    }
    for policy in quench_runtime::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();
        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
    }
    interpreted_output.take()
}

/// Runs `source` interpreted and compiled, each printing into its own buffer: each run must
/// print `expected`.
fn assert_output_in_both_modes(source: &str, file: &str, expected: &[&str]) {
    let program = Engine::specialize(source, file).unwrap();
    for mode in [None, Some(quench_runtime::ExecutionMode::Compiled)] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        if let Some(mode) = mode {
            vm.set_execution_mode(mode);
        }
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{mode:?}");
    }
}

/// The lines `source` prints when it runs in a fresh VM under the default mode.
fn printed_lines(source: &str, file: &str) -> Vec<String> {
    printed_program(&Engine::specialize(source, file).unwrap())
}

/// The lines `program` prints when it runs in a fresh VM under the default mode.
fn printed_program(program: &quench_runtime::ResidualProgram) -> Vec<String> {
    let output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(output.clone()))
        .execute(program)
        .unwrap();
    output.take()
}

/// What `program` prints run in `mode` under `policy` with JIT diagnostics on, and its VM.
fn printed_run(
    program: &quench_runtime::ResidualProgram,
    mode: quench_runtime::ExecutionMode,
    policy: quench_runtime::MemoryPolicy,
) -> (Vec<String>, Vm) {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_memory_policy(policy);
    vm.set_execution_mode(mode);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(program).unwrap();
    (output.take(), vm)
}

/// Runs `source` once specialized and once unspecialized, each printing into its own buffer:
/// each run must print `expected`.
fn assert_printed_in_both_forms(source: &str, file: &str, expected: &[&str]) {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, file).unwrap();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{file}");
    }
}

/// Runs `source` in a fresh VM, once as a compiled program and once as a specialized one.
fn run_both_forms(source: &str, file: &str) {
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest::script(source, file)).unwrap(),
        Engine::specialize(source, file).unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

/// Runs `source` once specialized and once unspecialized, and each program again after a binary
/// round trip through a temporary file named with `tag`.
fn run_each_form_and_binary_round_trip(source: &str, file: &str, tag: &str) {
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let program = compile(source, file).unwrap();
        Vm::new(TestHost::default()).execute(&program).unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-{tag}-{}-{}",
            std::process::id(),
            program.specialized
        ));
        program.write_binary(&path).unwrap();
        let decoded = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
        Vm::new(TestHost::default()).execute(&decoded).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}

/// After a collection, the weak handles of the released inputs are dead.
fn assert_collected(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    handles: impl IntoIterator<Item = quench_runtime::heap::WeakHandle>,
) {
    vm.collect_now(program);
    for handle in handles {
        assert!(vm.heap.weak_value(handle).is_none());
    }
}

/// The `kind` property of the error `error` threw, as text.
fn thrown_kind(vm: &mut Vm, program: &quench_runtime::ResidualProgram, error: &JsError) -> String {
    let atom = vm.intern_atom("kind");
    let kind = vm.own_property(error.thrown_value().unwrap(), atom).unwrap();
    vm.to_string(program, kind).unwrap()
}

/// The root and active call-root counts a call must leave as it found them.
fn root_census(vm: &Vm) -> (usize, usize) {
    (vm.heap.root_count_for_test(), vm.active.call_roots.len())
}

/// Calls the global factories `names` of `program`; each value stays rooted until all are made.
fn factory_results(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    names: &[&str],
) -> Vec<Value> {
    let mut values = Vec::new();
    let mut owners = Vec::new();
    for &name in names {
        let atom = vm.intern_atom(name);
        let factory = vm.own_property(vm.realm.globals, atom).unwrap();
        let value = vm
            .call_value(program, factory, Value::UNDEFINED, &[])
            .unwrap();
        values.push(value);
        owners.push(vm.heap.root(value));
    }
    for owner in owners {
        vm.heap.release_root(owner);
    }
    values
}

/// The weak handles of `values`, taken while they are alive.
fn weak_handles_of(vm: &Vm, values: &[Value]) -> Vec<quench_runtime::heap::WeakHandle> {
    values
        .iter()
        .map(|v| vm.heap.weak_handle(*v).unwrap())
        .collect()
}

/// The global binding `name` of `vm`'s realm.
fn global_binding(vm: &mut Vm, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    vm.own_property(vm.realm.globals, atom).unwrap()
}

/// Calls the global function `name` of `program` in `vm` with `args`, returning its result.
fn call_global(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    name: &str,
    args: &[Value],
) -> Value {
    let function = global_binding(vm, name);
    vm.call_value(program, function, Value::UNDEFINED, args)
        .unwrap()
}

fn pending_await_continuations(vm: &mut Vm) -> usize {
    let mut pending = 0;
    vm.heap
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
        vm.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        globals
            .iter()
            .map(|global| {
                let atom = vm.intern_atom(global);
                vm.own_property(vm.realm.globals, atom)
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
    let count = vm.atom.sequence.len();
    let names = (0..count as u32)
        .map(quench_runtime::bytecode::Atom::from_raw)
        .filter(|atom| {
            let name = vm.atom_name(*atom);
            name.starts_with("\0quench:private:") && name.ends_with(&suffix)
        })
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 1, "one identity for #{label}");
    vm.private.classes.unique_name(names[0])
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
        compiled.programs.enable_js_jit_diagnostics();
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
                .osr_diagnostics(&compiled.specializations().borrow()),
        ));
    }
    diagnostics
}

/// Runs `source` and returns what it printed, with the collections its run made.
fn leaf_call_output(source: &str, name: &str) -> (Vec<String>, u64) {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, name).unwrap();
    let epoch = vm.heap.collection_epoch();
    vm.execute(&program).unwrap();
    let collections = vm.heap.collection_epoch() - epoch;
    let printed = output.borrow().clone();
    (printed, collections)
}

/// Runs `source` interpreted and compiled and requires the same answer, which the interpreter
/// leaves in `globalThis.answer`.
fn assert_cell_crossings_match(source: &str) {
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert!(run.outcome.answer.is_some(), "the source leaves its answer");
}
