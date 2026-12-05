//! VM regressions: regexp construction roots.

use super::*;

type CompileFn =
    fn(&str, &str) -> Result<quench_runtime::ResidualProgram, Vec<quench_runtime::Diagnostic>>;

/// Construction cases with the protocol phases each one observes, in order.
const CONSTRUCTION_CASES: [(&str, &[&str]); 5] = [
    ("identity", &["is-regexp", "constructor"]),
    (
        "observable-call",
        &[
            "is-regexp",
            "constructor",
            "source",
            "flags",
            "source-string",
            "flags-string",
        ],
    ),
    (
        "observable-new",
        &[
            "is-regexp",
            "source",
            "flags",
            "prototype",
            "source-string",
            "flags-string",
        ],
    ),
    (
        "raw-new",
        &["is-regexp", "prototype", "source-string", "flags-string"],
    ),
    ("internal-new", &["is-regexp", "prototype", "flags-string"]),
];

/// Entrypoint cases with the phases at which each one can throw.
const ENTRYPOINT_CASES: [(&str, &[&str]); 5] = [
    ("compile", &["input", "flags-string"]),
    (
        "format",
        &["source", "source-string", "flags", "flags-string"],
    ),
    (
        "flags",
        &[
            "hasIndices",
            "global",
            "ignoreCase",
            "multiline",
            "dotAll",
            "unicode",
            "unicodeSets",
            "sticky",
        ],
    ),
    ("exec", &["input", "last-index"]),
    ("test", &["input", "exec-get", "exec-call"]),
];

/// Native dispatch cases with the phases at which each one can throw.
const NATIVE_DISPATCH_CASES: [(Native, &str, &[&str]); 3] = [
    (
        Native::StringSubstring,
        "substring",
        &["input", "first", "second"],
    ),
    (Native::StringConcat, "concat", &["input", "first", "second"]),
    (Native::StringAnchor, "anchor", &["input", "first"]),
];

#[test]
fn regexp_construction_roots_protocol_inputs_and_initialization_projections() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (kind, phases) in CONSTRUCTION_CASES {
            for phase in phases {
                for abrupt in [false, true] {
                    check_construction_case(compile, kind, phase, abrupt);
                }
            }
        }
    }
}

/// Source of the pattern, flags and target factories; `phase` throws or collects at its step.
fn construction_case_source(kind: &str, phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                        function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                        function text(name,value){{return {{[Symbol.toPrimitive](hint){{hit(name);if(hint!=='string')throw {{kind:'hint'}};return value;}}}};}}
                        function pattern(){{if('{kind}'==='internal-new'){{var value=/a/g;Object.defineProperty(value,Symbol.match,{{get(){{hit('is-regexp');return false;}}}});return value;}}
                            return {{get [Symbol.match](){{hit('is-regexp');return '{kind}'!=='raw-new';}},get constructor(){{hit('constructor');return '{kind}'==='identity'?RegExp:null;}},get source(){{hit('source');return text('source-string','a');}},get flags(){{hit('flags');return text('flags-string','i');}},[Symbol.toPrimitive](hint){{hit('source-string');if(hint!=='string')throw {{kind:'hint'}};return 'a';}}}};}}
                        function flags(){{return text('flags-string','i');}}
                        function target(){{return new Proxy(function(){{}},{{get(object,key,receiver){{if(key==='prototype'){{hit('prototype');return {{tag:42}};}}return Reflect.get(object,key,receiver);}}}});}}
                    "#
    )
}

fn check_construction_case(compile: CompileFn, kind: &str, phase: &str, abrupt: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = construction_case_source(kind, phase, abrupt);
    let program = compile(&source, "regexp-construction-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let construct = kind.ends_with("new");
    let explicit_flags = matches!(kind, "raw-new" | "internal-new");
    let values = factory_values(&mut vm, &program, explicit_flags, construct);
    let handles = values
        .iter()
        .map(|value| vm.heap.weak_handle(*value).unwrap())
        .collect::<Vec<_>>();
    let roots = vm.heap.root_count_for_test();
    let calls = vm.active_call_roots.len();
    let args = if explicit_flags {
        &values[..2]
    } else {
        &values[..1]
    };
    let target = construct.then(|| *values.last().unwrap());
    let outcome = vm.construct_regexp_native(&program, args, target);
    let case = format!("{kind}/{phase}/{abrupt}");
    assert_eq!(outcome.is_ok(), !abrupt, "{case}");
    assert_call_roots_held(&vm, &case, roots, calls, &handles, &values);
    assert_construction_outcome(
        &mut vm,
        &program,
        (kind, phase, construct),
        &values,
        outcome,
    );
    collect_and_assert_released(&mut vm, &program, handles);
}

/// Checks that a call left the root and call-root counts unchanged and kept each rooted value alive.
fn assert_call_roots_held(
    vm: &Vm,
    case: &str,
    roots: usize,
    calls: usize,
    handles: &[quench_runtime::heap::WeakHandle],
    values: &[Value],
) {
    assert_eq!(vm.heap.root_count_for_test(), roots, "{case}");
    assert_eq!(vm.active_call_roots.len(), calls, "{case}");
    for (handle, value) in handles.iter().zip(values) {
        assert_eq!(vm.heap.weak_value(*handle), Some(*value), "{case}");
    }
}

/// Collects, then checks that every weakly held value was released.
fn collect_and_assert_released(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    handles: Vec<quench_runtime::heap::WeakHandle>,
) {
    vm.collect_now(program);
    for handle in handles {
        assert!(vm.heap.weak_value(handle).is_none());
    }
}

/// Checks a construction result against its case: the identity, a fresh RegExp, or the thrown kind.
fn assert_construction_outcome(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    (kind, phase, construct): (&str, &str, bool),
    values: &[Value],
    outcome: Result<Value, JsError>,
) {
    match outcome {
        Ok(value) if kind == "identity" => assert_eq!(value, values[0]),
        Ok(value) => assert_constructed_regexp(vm, program, value, construct),
        Err(error) => {
            let atom = vm.intern_atom("kind");
            let value = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(program, value).unwrap(), phase);
        }
    }
}

/// Checks a fresh RegExp built from the `a`/`i` factories, and the target prototype when constructing.
fn assert_constructed_regexp(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    value: Value,
    construct: bool,
) {
    let owner = vm.heap.root(value);
    vm.collect_now(program);
    let Some(super::super::Cell::RegExp { object, meta, .. }) = vm.heap.get(value) else {
        panic!("constructor returns RegExp");
    };
    let (source, flags) = (&meta.source, meta.flags.text());
    assert_eq!(source.units(), &[u16::from(b'a')]);
    assert_eq!(flags, "i");
    if construct {
        let proto = object.proto();
        let atom = vm.intern_atom("tag");
        let tag = vm.own_property(proto, atom).unwrap();
        assert_eq!(tag, Value::number(42.0));
    }
    vm.heap.release_root(owner);
}

/// Calls each named global factory in order, rooting every value; the caller releases the owners.
fn call_factories<'a>(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    names: impl IntoIterator<Item = &'a str>,
) -> (Vec<Value>, Vec<quench_runtime::RootId>) {
    let mut values = Vec::new();
    let mut owners = Vec::new();
    for name in names {
        let atom = vm.intern_atom(name);
        let factory = vm.own_property(vm.realm.globals, atom).unwrap();
        let value = vm
            .call_value(program, factory, Value::UNDEFINED, &[])
            .unwrap();
        values.push(value);
        owners.push(vm.heap.root(value));
    }
    (values, owners)
}

fn release_roots(vm: &mut Vm, owners: &[quench_runtime::RootId]) {
    for owner in owners {
        vm.heap.release_root(*owner);
    }
}

/// Values of the pattern, flags and target factories, each rooted until released.
fn factory_values(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    explicit_flags: bool,
    construct: bool,
) -> Vec<Value> {
    let names = [
        Some("pattern"),
        explicit_flags.then_some("flags"),
        construct.then_some("target"),
    ];
    let (values, owners) = call_factories(vm, program, names.into_iter().flatten());
    release_roots(vm, &owners);
    values
}

#[test]
fn regexp_entrypoints_root_receivers_and_arguments_through_callbacks() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (kind, phases) in ENTRYPOINT_CASES {
            for phase in phases {
                for abrupt in [false, true] {
                    check_entrypoint_case(compile, kind, phase, abrupt);
                }
            }
        }
    }
}

/// Source of the receiver and argument factories of one entrypoint case.
fn entrypoint_case_source(kind: &str, phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                    function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function text(name,value){{return {{[Symbol.toPrimitive](hint){{hit(name);if(hint!=='string')throw {{kind:'hint'}};return value;}}}};}}
                    function input(){{return text('input','a');}}
                    function flags(){{return text('flags-string','g');}}
                    function receiver(){{if('{kind}'==='compile')return /old/;
                        if('{kind}'==='exec'){{var value=/a/g;value.lastIndex={{[Symbol.toPrimitive](hint){{hit('last-index');if(hint!=='number')throw {{kind:'index-hint'}};return 0;}}}};return value;}}
                        if('{kind}'==='test')return {{get exec(){{hit('exec-get');return function(input){{hit('exec-call');if(input!=='a')throw {{kind:'input'}};return {{}};}};}}}};
                        if('{kind}'==='format')return {{get source(){{hit('source');return text('source-string','a');}},get flags(){{hit('flags');return text('flags-string','g');}}}};
                        var result={{}};for(var name of ['hasIndices','global','ignoreCase','multiline','dotAll','unicode','unicodeSets','sticky']){{(function(name){{Object.defineProperty(result,name,{{get(){{hit(name);return true;}}}});}})(name);}}return result;
                    }}
                "#
    )
}

/// Calls the receiver and argument factories of one entrypoint case, rooted until the call starts.
fn entrypoint_values(vm: &mut Vm, program: &quench_runtime::ResidualProgram, kind: &str) -> Vec<Value> {
    let (values, owners) = call_factories(
        vm,
        program,
        [
            Some("receiver"),
            matches!(kind, "compile" | "exec" | "test").then_some("input"),
            (kind == "compile").then_some("flags"),
        ]
        .into_iter()
        .flatten(),
    );
    release_roots(vm, &owners);
    values
}

/// Calls the entrypoint of `kind` on its receiver and arguments.
fn call_entrypoint(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    kind: &str,
    values: &[Value],
) -> Result<Value, JsError> {
    match kind {
        "compile" => vm.regexp_compile_native(program, values[0], &values[1..]),
        "format" => vm.regexp_to_string_native(program, values[0]),
        "flags" => vm.regexp_flags_native(program, values[0]),
        "exec" => vm.regexp_builtin_exec(program, values[0], &values[1..]),
        "test" => vm.regexp_test(program, values[0], &values[1..]),
        _ => unreachable!(),
    }
}

fn check_entrypoint_case(compile: CompileFn, kind: &str, phase: &str, abrupt: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = entrypoint_case_source(kind, phase, abrupt);
    let program = compile(&source, "regexp-entrypoint-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let values = entrypoint_values(&mut vm, &program, kind);
    let handles = regexp_entrypoint_weak_handles(&vm, &values);
    let roots = vm.heap.root_count_for_test();
    let calls = vm.active_call_roots.len();
    let case = format!("{kind}/{phase}/{abrupt}");
    let outcome = call_entrypoint(&mut vm, &program, kind, &values);
    assert_eq!(outcome.is_ok(), !abrupt, "{case}");
    assert_call_roots_held(&vm, &case, roots, calls, &handles, &values);
    match outcome {
        Ok(value) => assert_entrypoint_result(&mut vm, &program, kind, value, values[0]),
        Err(error) => {
            let atom = vm.intern_atom("kind");
            let value = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(&program, value).unwrap(), phase);
        }
    }
    collect_and_assert_released(&mut vm, &program, handles);
}

/// Checks the value an entrypoint returned, which stays rooted while the program collects.
fn assert_entrypoint_result(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    kind: &str,
    value: Value,
    receiver: Value,
) {
    let owner = vm.heap.root(value);
    vm.collect_now(program);
    match kind {
        "compile" => {
            assert_eq!(value, receiver);
            let Some(super::super::Cell::RegExp { meta, .. }) = vm.heap.get(value) else {
                panic!("compiled receiver retained");
            };
            let (source, flags) = (&meta.source, meta.flags.text());
            assert_eq!(source.units(), &[u16::from(b'a')]);
            assert_eq!(flags, "g");
        }
        "format" => assert_eq!(vm.to_string(program, value).unwrap(), "/a/g"),
        "flags" => assert_eq!(vm.to_string(program, value).unwrap(), "dgimsuvy"),
        "test" => assert_eq!(value, Value::TRUE),
        "exec" => {
            let matched = vm.get_index(program, value, Value::number(0.0)).unwrap();
            assert_eq!(vm.to_string(program, matched).unwrap(), "a");
        }
        _ => unreachable!(),
    };
    vm.heap.release_root(owner);
}

fn regexp_entrypoint_weak_handles(
    vm: &Vm,
    values: &[Value],
) -> Vec<quench_runtime::heap::WeakHandle> {
    values
        .iter()
        .map(|value| vm.heap.weak_handle(*value).unwrap())
        .collect()
}

#[test]
fn native_dispatch_roots_raw_inputs_through_receiver_normalization_and_calls() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (native, kind, phases) in [
            (
                Native::StringSubstring,
                "substring",
                &["input", "first", "second"][..],
            ),
            (
                Native::StringConcat,
                "concat",
                &["input", "first", "second"][..],
            ),
            (Native::StringAnchor, "anchor", &["input", "first"][..]),
        ] {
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

/// Calls the native directly, or through the guarded callee when one is given.
fn call_native_case(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    native: Native,
    values: &[Value],
    callee: Option<Value>,
) -> Result<Value, JsError> {
    match callee {
        Some(function) => {
            vm.call_native_guarded(program, native, values[0], &values[1..], function)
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
    let calls = vm.active_call_roots.len();
    let active_native = vm.host_frame_count();
    let callee = (entry == "guarded").then(|| {
        let function = vm.native_with_env(native, Value::UNDEFINED);
        (function, vm.heap.weak_handle(function).unwrap())
    });
    let outcome = call_native_case(&mut vm, &program, native, &values, callee.map(|(function, _)| function));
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
