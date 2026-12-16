//! Embedding API regressions, by domain.

use super::*;
use crate::ext_traits::*;

use crate::test_oracle::{BOTH_FORMS, Form, assert_output, binary_round_trip};
use quench_runtime::test_host::TestHost;

#[path = "api_tests/class_eval.rs"]
mod class_eval;
#[path = "api_tests/constructors.rs"]
mod constructors;
#[path = "api_tests/dates.rs"]
mod dates;
#[path = "api_tests/errors.rs"]
mod errors;
#[path = "api_tests/gc_roots.rs"]
mod gc_roots;
#[path = "api_tests/modules.rs"]
mod modules;
#[path = "api_tests/scopes.rs"]
mod scopes;
#[path = "api_tests/stack_limits.rs"]
mod stack_limits;
#[path = "api_tests/typed_arrays.rs"]
mod typed_arrays;

#[test]
fn relational_add_preserves_exits_widening_and_observable_conversions() {
    let source = r#"
        function inclusive(sum, i, bound) {
            for (; i <= bound; i++) sum = sum + 3;
            return [sum, i].join(',');
        }
        function strict(sum, i, bound) {
            for (; i < bound; i++) sum = sum + -5;
            return [sum, i].join(',');
        }
        function check(actual, expected) {
            if (actual !== expected) throw Error(actual + ' != ' + expected);
        }
        check(inclusive(-1, 5, 4), '-1,5');
        check(inclusive(1, 5, 5), '4,6');
        check(inclusive(-2, 1, 100003), '300007,100004');
        check(inclusive(2147483640, 1, 8), '2147483664,9');
        check(inclusive(1, 2147483643, 2147483647), '16,2147483648');
        check(strict(0, 2, 32771), '-163845,32771');
        check(strict(-2147483640, 1, 5), '-2147483660,5');
        check(inclusive('a', 1, 3), 'a333,4');
        check(strict(1.5, -1, 3.5), '-23.5,4');
        let calls = 0;
        check(inclusive(0, 0, {valueOf(){ calls++; return 7; }}), '24,8');
        check(calls, 9);
        function shrinking(i, bound) {
            for (; i < bound; i++) bound = bound + -1;
            return [i, bound].join(',');
        }
        check(shrinking(1, 10), '6,5');
        function doubleStep(i, bound) {
            for (; i < bound; i++) i = i + 2;
            return i;
        }
        check(doubleStep(1, 12), 13);
    "#;
    let program = Engine::specialize(source, "relational-add.js").unwrap();
    let mut runtime = Runtime::new(TestHost::default());
    runtime.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    runtime.execute(&program).unwrap();
}

#[test]
fn scoped_entry_applies_policies_and_releases_the_host_on_return_and_error() {
    use quench_runtime::{EntryRuntime, ExecutionMode, MemoryPolicy, Teardown};
    use std::rc::Rc;

    for outcome in [Ok(7), Err("entry failed")] {
        let state = Rc::new(());
        let host = TestHost::default().with_state(state.clone());
        let result = EntryRuntime::with(
            || Runtime::new_bare(host),
            ExecutionMode::Interpreted,
            MemoryPolicy::MemoryFirst,
            Teardown::Free,
            |runtime| {
                assert_eq!(runtime.execution_mode(), ExecutionMode::Interpreted);
                assert_eq!(runtime.memory_policy(), MemoryPolicy::MemoryFirst);
                assert_eq!(Rc::strong_count(&state), 2);
                outcome
            },
        );
        assert_eq!(result, outcome);
        assert_eq!(Rc::strong_count(&state), 1);
    }
}

#[test]
fn accessor_slots_keep_per_object_functions_across_collection_and_restore() {
    let program = Engine::specialize(
        r#"
        (function () {
            function make(n) {
                const o = {};
                Object.defineProperty(o, "read", {get() {return n}, enumerable: true});
                Object.defineProperty(o, "both", {
                    get() {return n}, set(v) {n = v}, configurable: true
                });
                Object.defineProperty(o, "write", {set(v) {n = v + 1}});
                return o;
            }
            if (!globalThis.saved) {
                globalThis.saved = [make(1), make(2)];
                return;
            }
            const [a, b] = globalThis.saved;
            a.both = 11;
            b.write = 24;
            const d = Object.getOwnPropertyDescriptor(a, "both");
            if (a.read !== 11 || b.both !== 25 || !d.configurable || d.enumerable ||
                Object.keys(b).join() !== "read") throw Error("wrong descriptor");
            delete a.both;
            a.both = 37;
            console.log(a.both, a.read, b.both);
        })();
    "#,
        "accessor-slots.js",
    )
    .unwrap();
    let mut runtime = Runtime::new(TestHost::default());
    runtime.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    runtime.execute(&program).unwrap();
    let bytes = runtime.snapshot_at_rest(&program, |_, _| Ok(())).unwrap();
    let host = TestHost::default();
    let mut restored = Runtime::new_restored(host.clone());
    restored.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    restored
        .restore_snapshot(std::rc::Rc::new(bytes), &program, |_, _| Ok(()))
        .unwrap();
    restored.execute_restored(&program).unwrap();
    assert_eq!(host.lines().as_slice(), ["37 11 25"]);
}

#[test]
fn typeof_names_follow_the_heap_across_replacement_and_restore() {
    let source = r#"
        const values = [undefined, null, false, 1, 1n, "", Symbol(), function() {}];
        const names = values.map(value => typeof value).join(",");
        if (names !== "undefined,object,boolean,number,bigint,string,symbol,function") {
            throw new Error(names);
        }
    "#;
    let program = Engine::specialize(source, "heap-names.js").unwrap();
    let mut runtime = Runtime::new(TestHost::default());
    runtime.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    runtime.execute(&program).unwrap();
    runtime.execute(&program).unwrap();
    let snapshot = runtime.build_snapshot(&program, |_, _| Ok(())).unwrap();
    let mut restored = Runtime::new_restored(TestHost::default());
    restored.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    restored
        .restore_snapshot(std::rc::Rc::new(snapshot), &program, |_, _| Ok(()))
        .unwrap();
    restored.execute_restored(&program).unwrap();
}

#[test]
fn a_restored_runtime_adopts_the_process_tier_enrollment_again() {
    let program = Engine::specialize("1;", "restore-tier.js").unwrap();
    let mut builder = Runtime::new(TestHost::default());
    let snapshot = builder.build_snapshot(&program, |_, _| Ok(())).unwrap();
    let mut restored = Runtime::new(TestHost::default());
    restored.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    assert!(
        restored.vm.methods_enrolled_in_lane(),
        "the mode enrolls the lane-body tier"
    );
    restored
        .restore_snapshot(std::rc::Rc::new(snapshot), &program, |_, _| Ok(()))
        .unwrap();
    assert_eq!(
        restored.execution_mode(),
        quench_runtime::ExecutionMode::Compiled
    );
    assert!(
        restored.vm.methods_enrolled_in_lane(),
        "a restore carries the realm, not the tier enrollment"
    );
}

/// Runs `source` as `regression.js` in both compile forms, each interpreted: it must print `expected`.
fn assert_output_in_execution_modes(source: &str, expected: &[&str]) {
    assert_output(source, "regression.js", expected, BOTH_FORMS);
}

/// Checks every `fixtures/output` file prints its expected lines, in the `Form`s its `// forms:`
/// line names (default: both compile forms).
#[test]
fn output_fixtures_print_their_expected_lines() {
    // The subset fixtures are sized for the runtime's worker stack, not the test thread's.
    quench_runtime::test_host::on_worker_stack(|| {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/output"));
        let mut failures = Vec::new();
        for fixture in quench_runtime::test_host::fixtures(dir) {
            let forms: Vec<Form> = match fixture.forms() {
                Some(names) => names
                    .into_iter()
                    .map(|name| Form::named(name).unwrap())
                    .collect(),
                None => BOTH_FORMS.to_vec(),
            };
            let expected: Vec<&str> = fixture.expected.iter().map(String::as_str).collect();
            let check = || assert_output(&fixture.source, &fixture.name, &expected, &forms);
            if std::panic::catch_unwind(check).is_err() {
                failures.push(fixture.name);
            }
        }
        assert!(failures.is_empty(), "failing fixtures: {failures:?}");
    });
}

/// Runs `program` in a fresh runtime and checks the lines it printed.
fn assert_prints(program: &ResidualProgram, expected: &[&str]) {
    let host = TestHost::default().with_test262();
    let view = host.clone();
    Runtime::new(host).execute(program).unwrap();
    assert_eq!(view.lines().as_slice(), expected);
}

#[test]
fn generic_reference_matches_specialized_output() {
    let source = "var proto = { answer: 41 }; var other = Object.create({ answer: 1 }); var object = Object.create(proto); object.add = function(value) { return value + 1; }; function read(value) { return value.answer; } print(read(object) + read(other) + object.add(1));";
    let optimized_host = TestHost::default().with_test262();
    let optimized_view = optimized_host.clone();
    let mut optimized = Runtime::new(optimized_host);
    let optimized_program = Engine::specialize(source, "optimized.js").unwrap();
    assert!(optimized_program.specialized);
    assert!(optimized_program.cache_sites.get() > 0);
    assert!(optimized_program.functions.iter().any(|function| {
        function
            .code
            .iter()
            .any(|instruction| instruction.op() == quench_runtime::bytecode::Op::GetField)
    }));
    optimized.execute(&optimized_program).unwrap();

    let generic_host = TestHost::default().with_test262();
    let generic_view = generic_host.clone();
    let mut generic = Runtime::new(generic_host);
    let generic_program = Engine::specialize_unspecialized(source, "generic.js").unwrap();
    assert!(!generic_program.specialized);
    generic.execute(&generic_program).unwrap();

    assert_eq!(
        optimized_view.lines().as_slice(),
        generic_view.lines().as_slice()
    );
}

#[test]
fn wide_instruction_side_table_executes_through_the_general_core() {
    let source = format!("print([{}].length);", "0,".repeat(4097));
    let host = TestHost::default().with_test262();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    let program = Engine::specialize(&source, "wide.js").unwrap();
    assert!(
        program
            .functions
            .iter()
            .any(|function| !function.wide.is_empty())
    );
    let decoded = binary_round_trip(&program, "wide.js");
    assert!(
        decoded
            .functions
            .iter()
            .any(|function| !function.wide.is_empty())
    );
    runtime.execute(&decoded).unwrap();
    assert_eq!(view.lines().as_slice(), ["4097"]);
}

#[test]
fn indexed_properties_follow_live_slot_order_and_latest_attributes() {
    let source = r#"
        function check(n) {
            const object = {};
            const order = [];
            for (let i = 0; i < n; i++) {
                const key = "p" + i;
                object[key] = i;
                order.push(key);
            }
            Object.defineProperty(object, "p1", {enumerable: false, writable: false});
            Object.defineProperty(object, "p2", {enumerable: false});
            Object.defineProperty(object, "p2", {enumerable: true});
            delete object.p1;
            object.p1 = 99;
            order.splice(1, 1);
            order.push("p1");
            Object.defineProperty(object, "p3", {get() { return 7 }, enumerable: false});
            for (let i = 0; i < 32; i++) {
                if (object.p0 !== 0 || object.p1 !== 99 || object.p3 !== 7) throw Error("lookup");
            }
            if (Object.getOwnPropertyNames(object).join() !== order.join()) throw Error("order");
            const keys = order.filter(k => k !== "p3");
            if (Object.keys(object).join() !== keys.join()) throw Error("enumerability");
            object.p1 = 100;
            if (object.p1 !== 100) throw Error("stale attributes");
        }
        check(8);
        check(96);
    "#;
    let program = Engine::specialize(source, "shape-slots.js").unwrap();
    let mut runtime = Runtime::new(TestHost::default());
    runtime.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    runtime.execute(&program).unwrap();
}

#[test]
fn first_realm_and_replacement_install_the_same_roots_and_drain_jobs() {
    use quench_runtime::{EntryRuntime, ExecutionMode, MemoryPolicy, Teardown};

    let source = r#"
        const obj = {x: 7};
        console.log(typeof previous, typeof obj, typeof obj.x, obj.x);
        Promise.resolve(obj).then(v => console.log(typeof v.x, v.x));
    "#;
    let program = Engine::specialize(source, "first.js").unwrap();
    let fresh = TestHost::default();
    EntryRuntime::run_script(
        fresh.clone(),
        &program,
        ExecutionMode::Interpreted,
        MemoryPolicy::MemoryFirst,
        Teardown::Free,
    ).unwrap();
    assert_eq!(fresh.lines().as_slice(), ["undefined object number 7", "number 7"]);

    let reused = TestHost::default();
    let mut runtime = Runtime::new(reused.clone());
    runtime.set_execution_mode(ExecutionMode::Interpreted);
    runtime.set_memory_policy(MemoryPolicy::MemoryFirst);
    let previous = Engine::specialize("var previous = {x: 'old'};", "old.js").unwrap();
    runtime.execute(&previous).unwrap();
    runtime.execute(&program).unwrap();
    assert_eq!(reused.lines().as_slice(), fresh.lines().as_slice());
}

#[test]
fn a_failed_first_entry_releases_its_host() {
    use quench_runtime::{EntryRuntime, ExecutionMode, MemoryPolicy, Teardown};
    use std::rc::Rc;

    let state = Rc::new(());
    let host = TestHost::default().with_state(state.clone());
    let program = Engine::specialize("throw 17;", "failure.js").unwrap();
    let result = EntryRuntime::run_script(
        host,
        &program,
        ExecutionMode::Interpreted,
        MemoryPolicy::MemoryFirst,
        Teardown::Free,
    );
    assert!(result.is_err());
    assert_eq!(Rc::strong_count(&state), 1);
}

#[test]
fn script_entry_checks_source_and_materializes_nested_bodies_on_call() {
    use quench_runtime::{Engine, ExecutionRequest, Runtime, SystemHost};
    let mut runtime = Runtime::new(SystemHost);
    let source = r#"
        function later(x) {
            function add(y) { return x + y; }
            return add;
        }
        const callbacks = [later];
        if (callbacks[0](7)(11) !== 18 || callbacks[0](3)(5) !== 8)
            throw Error("stale capture");
    "#;
    let program = runtime
        .compile_entry(ExecutionRequest::script(source, "entry.js"))
        .unwrap();
    let general = Engine::specialize(source, "entry.js").unwrap();
    assert!(program.function_count() < general.function_count());
    program.validate_unless_proven().unwrap();
    let mut edited = program.clone();
    edited.functions = Vec::new().into();
    assert!(edited.validate_unless_proven().is_err());
    runtime.execute(&program).unwrap();
    runtime.execute(&general).unwrap();
    let broken = "function later(){ function bad(){ const x; } }";
    assert!(Engine::specialize_entry_script(broken, "bad.js").is_err());
}
