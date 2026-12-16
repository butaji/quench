//! VM regressions: native dispatch roots through receiver normalization and calls.

use super::*;

/// Native dispatch cases with the phases at which each one can throw.
const NATIVE_DISPATCH_CASES: [(Native, &str, &[&str]); 3] = [
    (
        Native::StringSubstring,
        "substring",
        &["input", "first", "second"],
    ),
    (
        Native::StringConcat,
        "concat",
        &["input", "first", "second"],
    ),
    (Native::StringAnchor, "anchor", &["input", "first"]),
];

#[test]
fn native_dispatch_roots_raw_inputs_through_receiver_normalization_and_calls() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (native, kind, phases) in NATIVE_DISPATCH_CASES {
            for phase in phases {
                for abrupt in [false, true] {
                    for entry in ["direct", "guarded"] {
                        check_native_dispatch_case(compile, native, kind, phase, abrupt, entry);
                    }
                }
            }
        }
    }
}

/// Source of the raw receiver and argument factories of one native dispatch case.
fn native_dispatch_source(kind: &str, phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                    function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function receiver(){{return {{[Symbol.toPrimitive](hint){{hit('input');if(hint!=='string')throw {{kind:'input-hint'}};return 'abc';}}}};}}
                    function first(){{return {{[Symbol.toPrimitive](hint){{hit('first');if(hint!==('{kind}'==='substring'?'number':'string'))throw {{kind:'first-hint'}};return '{kind}'==='substring'?1:'X';}}}};}}
                    function second(){{return {{[Symbol.toPrimitive](hint){{hit('second');if(hint!==('{kind}'==='substring'?'number':'string'))throw {{kind:'second-hint'}};return '{kind}'==='substring'?2:'Y';}}}};}}
                "#
    )
}

/// Calls the raw receiver and argument factories of one native dispatch case.
fn native_dispatch_values(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    kind: &str,
) -> (Vec<Value>, Vec<quench_runtime::RootId>) {
    call_factories(
        vm,
        program,
        [
            Some("receiver"),
            Some("first"),
            (kind != "anchor").then_some("second"),
        ]
        .into_iter()
        .flatten(),
    )
}

/// The function a guarded dispatch runs through, with a weak handle that observes its release.
fn native_callee(
    vm: &mut Vm,
    native: Native,
    entry: &str,
) -> Option<(Value, quench_runtime::heap::WeakHandle)> {
    (entry == "guarded").then(|| {
        let function = vm.native_in(native, Value::UNDEFINED, Some(vm.realm.globals));
        (function, vm.heap.weak_handle(function).unwrap())
    })
}

/// Calls the native directly, or through the guarded callee when one is given.
fn call_native_case(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    native: Native,
    values: &[Value],
    callee: Option<&(Value, quench_runtime::heap::WeakHandle)>,
) -> Result<Value, JsError> {
    match callee {
        Some((function, _)) => {
            vm.call_native_activated::<false, true>(
                program,
                native,
                values[0],
                &values[1..],
                *function,
            )
        }
        None => vm.call_native(program, native, values[0], &values[1..]),
    }
}

fn check_native_dispatch_case(
    compile: CompileFn,
    native: Native,
    kind: &str,
    phase: &str,
    abrupt: bool,
    entry: &str,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = native_dispatch_source(kind, phase, abrupt);
    let program = compile(&source, "native-dispatch-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let (values, owners) = native_dispatch_values(&mut vm, &program, kind);
    if kind != "substring" {
        release_roots(&mut vm, &owners);
    }
    let handles = regexp_entrypoint_weak_handles(&vm, &values);
    let roots = vm.heap.root_count_for_test();
    let calls = vm.active.call_roots.len();
    let active_native = vm.host_frame_count();
    let callee = native_callee(&mut vm, native, entry);
    let outcome = call_native_case(&mut vm, &program, native, &values, callee.as_ref());
    let case = format!("{kind}/{phase}/{abrupt}");
    assert_eq!(vm.host_frame_count(), active_native);
    if let Some((function, handle)) = callee {
        assert_eq!(vm.heap.weak_value(handle), Some(function));
    }
    assert_eq!(outcome.is_ok(), !abrupt, "{case}");
    assert_call_roots_held(&vm, &case, roots, calls, &handles, &values);
    assert_native_dispatch_outcome(&mut vm, &program, (kind, phase), outcome);
    if kind == "substring" {
        release_roots(&mut vm, &owners);
    }
    collect_and_assert_released(&mut vm, &program, handles);
    if let Some((_, handle)) = callee {
        assert!(vm.heap.weak_value(handle).is_none());
    }
}

/// Checks the string a native call produced, or the thrown kind, for one dispatch case.
fn assert_native_dispatch_outcome(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    (kind, phase): (&str, &str),
    outcome: Result<Value, JsError>,
) {
    match outcome {
        Ok(value) => {
            let owner = vm.heap.root(value);
            vm.collect_now(program);
            assert_eq!(
                vm.to_string(program, value).unwrap(),
                match kind {
                    "concat" => "abcXY",
                    "anchor" => "<a name=\"X\">abc</a>",
                    "substring" => "b",
                    _ => unreachable!(),
                }
            );
            vm.heap.release_root(owner);
        }
        Err(error) => {
            let atom = vm.intern_atom("kind");
            let value = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(program, value).unwrap(), phase);
        }
    }
}
