//! What a closure keeps alive. A closure must keep every binding its code (or code nested
//! in it) can read, and nothing else: not a binding only a sibling closure reads, not a local
//! no closure reads, not its defining activation's `arguments` or receiver unless it can
//! observe them. Direct `eval` and `with` can name any binding, so a closure that runs them
//! keeps its whole scope chain.
//!
//! Each case runs as a script that stores the closure it keeps in the global `kept`, and a
//! `WeakRef` to each probed object in the global `weak` under the case's label. After the
//! script, a full collection runs with the kept objects of its job released; each probed
//! object must then be alive exactly when the case expects it. `release()` drops the
//! closure; after another collection every probed object must be gone.

use super::Vm;
use crate::test_host::TestHost;
use crate::{Engine, Value};
mod retention_cases;
use retention_cases::CASES;

/// One retention case: the script, and each probed label with whether the kept closure must
/// keep that object alive.
struct Case {
    name: &'static str,
    source: &'static str,
    probes: &'static [(Atom, bool)],
    /// Whether the case also runs `HOT_RUNS` times; the exact user example allocates a
    /// million elements per run and runs once.
    hot: bool,
}

const HARNESS: &str = "var weak = {}, kept = null;\nfunction release() { kept = null; }\n";

/// Runs `make` past the loop tier-up (the model's requirement for a short loop is a few thousand jumps) before the final run, so the closures are made
/// and their activations unwound by tiered code too.
const HOT_RUNS: u32 = 4000;

/// The compilations the interpreter, specialized and native tiers share.
fn compilations(source: &str, name: &str) -> [(Atom, crate::bytecode::ResidualProgram); 2] {
    [
        (crate::vm::static_atoms::static_atom!("specialized"), Engine::specialize(source, name).unwrap()),
        (crate::vm::static_atoms::static_atom!("unspecialized"),
            Engine::specialize_unspecialized(source, name).unwrap(),
        ),
    ]
}

/// Whether the object `weak[label]` refers to survived the last collection.
fn probe_alive(vm: &mut Vm, program: &crate::bytecode::ResidualProgram, label: &str) -> bool {
    let weak = crate::vm::static_atoms::static_atom!("weak");
    let weak = vm.own_property(vm.realm.globals, weak).unwrap();
    let label_atom = vm.intern_atom(label);
    let reference = vm.get_property(program, weak, label_atom).unwrap();
    match vm.heap.get(reference) {
        Some(super::Cell::WeakRef { target, .. }) => {
            target.is_some_and(|target| vm.heap.weak_value(target).is_some())
        }
        _ => panic!("weak.{label} is no WeakRef"),
    }
}

/// A full collection after the script's job: its WeakRef targets are released first.
fn collect(vm: &mut Vm, program: &crate::bytecode::ResidualProgram) {
    vm.clear_kept_objects();
    vm.collect_now(program);
}

fn new_vm(parallel: bool) -> Vm {
    let mut vm = Vm::new(TestHost::default().with_test262());
    if parallel {
        vm.heap.force_parallel_mark_for_test();
    }
    vm
}

/// Calls the kept closure, then `release`, which clears what the closure cannot read.
fn run_kept_and_release(vm: &mut Vm, program: &crate::bytecode::ResidualProgram) {
    let kept = crate::vm::static_atoms::static_atom!("kept");
    let kept = vm.own_property(vm.realm.globals, kept).unwrap();
    vm.call_value(program, kept, Value::UNDEFINED, &[]).unwrap();
    let release = crate::vm::static_atoms::static_atom!("release");
    let release = vm.own_property(vm.realm.globals, release).unwrap();
    vm.call_value(program, release, Value::UNDEFINED, &[])
        .unwrap();
}

fn check_case(case: &Case, runs: u32) {
    let source = format!(
        "{HARNESS}{}\nfor (let run = 0; run < {runs}; run++) kept = make();\nif (typeof kept !== 'function') throw new Error('no closure');\n",
        case.source
    );
    // Each case also runs with every full mark in parallel rounds (`force_parallel_mark_for_test`),
    // whose closure environment edges the collector follows between rounds.
    for parallel in [false, true] {
        for (compilation, program) in compilations(&source, case.name) {
            let compilation = if parallel {
                format!("{compilation}, parallel mark")
            } else {
                compilation.to_owned()
            };
            check_compilation(case, runs, parallel, &compilation, &program);
        }
    }
}

/// Runs one compilation of `case` with `runs` closure creations, then checks its probes before
/// and after the kept closure is dropped.
fn check_compilation(
    case: &Case,
    runs: u32,
    parallel: bool,
    compilation: &str,
    program: &crate::bytecode::ResidualProgram,
) {
    let mut vm = new_vm(parallel);
    vm.execute(program).unwrap();
    collect(&mut vm, program);
    for &(label, retained) in case.probes {
        assert_eq!(
            probe_alive(&mut vm, program, label),
            retained,
            "{} ({compilation}, {runs} runs): while the closure lives, {label} {}",
            case.name,
            if retained {
                "must stay alive"
            } else {
                "must be collected"
            },
        );
    }
    // The kept closure still runs after the collection cleared what it cannot read.
    run_kept_and_release(&mut vm, program);
    collect(&mut vm, program);
    for &(label, _) in case.probes {
        assert!(
            !probe_alive(&mut vm, program, label),
            "{} ({compilation}, {runs} runs): {label} must be collected once the closure is dropped",
            case.name,
        );
    }
}

macro_rules! retention_tests {
    ($($test:ident => $name:literal),* $(,)?) => {
        $(
            #[test]
            fn $test() {
                let case = CASES.iter().find(|case| case.name == $name).expect("a listed case");
                check_case(case, 1);
                if case.hot {
                    check_case(case, HOT_RUNS);
                }
            }
        )*

        #[test]
        fn closure_retention_cases_are_all_tested() {
            let tested = [$($name),*];
            for case in CASES {
                assert!(tested.contains(&case.name), "{} has no test", case.name);
            }
        }
    };
}

retention_tests! {
    closure_retention_user_example => "user_example",
    closure_retention_user_example_tiered => "user_example_tiered",
    closure_retention_sibling_capture => "sibling_capture",
    closure_retention_sibling_capture_kept_binding => "sibling_capture_kept_binding",
    closure_retention_uncaptured_local => "uncaptured_local",
    closure_retention_uncaptured_parameter => "uncaptured_parameter",
    closure_retention_arguments_captured_by_sibling => "arguments_captured_by_sibling",
    closure_retention_arguments_read_by_closure => "arguments_read_by_closure",
    closure_retention_receiver_of_non_arrow_closure => "receiver_of_non_arrow_closure",
    closure_retention_receiver_read_by_arrow => "receiver_read_by_arrow",
    closure_retention_block_sibling => "block_sibling",
    closure_retention_loop_body_siblings => "loop_body_siblings",
    closure_retention_loop_body_keeps_its_iteration => "loop_body_keeps_its_iteration",
    closure_retention_loop_iteration_shares_outer_binding => "loop_iteration_shares_outer_binding",
    closure_retention_catch_clause_sibling => "catch_clause_sibling",
    closure_retention_nested_closure_keeps_outer_binding => "nested_closure_keeps_outer_binding",
    closure_retention_generator_yielded_closure => "generator_yielded_closure",
    closure_retention_async_function_closure => "async_function_closure",
    closure_retention_class_constructor_closure => "class_constructor_closure",
    closure_retention_class_method_closure => "class_method_closure",
    closure_retention_class_method_super_home => "class_method_super_home",
    closure_retention_class_private_field_closure => "class_private_field_closure",
    closure_retention_class_field_initializer_reads_enclosing => "class_field_initializer_reads_enclosing",
    closure_retention_new_target_read_by_arrow => "new_target_read_by_arrow",
    closure_retention_global_var_reassigned_by_function => "global_var_reassigned_by_function",
    closure_retention_direct_eval_keeps_scope => "direct_eval_keeps_scope",
    closure_retention_sibling_direct_eval_keeps_scope => "sibling_direct_eval_keeps_scope",
    closure_retention_with_keeps_scope => "with_keeps_scope",
    closure_retention_many_closures_over_one_scope => "many_closures_over_one_scope",
    closure_retention_every_record_family => "every_record_family",
}
