//! VM regressions: regexp construction roots.

use super::*;

#[test]
fn regexp_construction_roots_protocol_inputs_and_initialization_projections() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (kind, phases) in [
            ("identity", &["is-regexp", "constructor"][..]),
            (
                "observable-call",
                &[
                    "is-regexp",
                    "constructor",
                    "source",
                    "flags",
                    "source-string",
                    "flags-string",
                ][..],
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
                ][..],
            ),
            (
                "raw-new",
                &["is-regexp", "prototype", "source-string", "flags-string"][..],
            ),
            (
                "internal-new",
                &["is-regexp", "prototype", "flags-string"][..],
            ),
        ] {
            for phase in phases {
                for abrupt in [false, true] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = format!(
                        r#"
                        function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                        function text(name,value){{return {{[Symbol.toPrimitive](hint){{hit(name);if(hint!=='string')throw {{kind:'hint'}};return value;}}}};}}
                        function pattern(){{if('{kind}'==='internal-new'){{var value=/a/g;Object.defineProperty(value,Symbol.match,{{get(){{hit('is-regexp');return false;}}}});return value;}}
                            return {{get [Symbol.match](){{hit('is-regexp');return '{kind}'!=='raw-new';}},get constructor(){{hit('constructor');return '{kind}'==='identity'?RegExp:null;}},get source(){{hit('source');return text('source-string','a');}},get flags(){{hit('flags');return text('flags-string','i');}},[Symbol.toPrimitive](hint){{hit('source-string');if(hint!=='string')throw {{kind:'hint'}};return 'a';}}}};}}
                        function flags(){{return text('flags-string','i');}}
                        function target(){{return new Proxy(function(){{}},{{get(object,key,receiver){{if(key==='prototype'){{hit('prototype');return {{tag:42}};}}return Reflect.get(object,key,receiver);}}}});}}
                    "#
                    );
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
                    assert_eq!(outcome.is_ok(), !abrupt, "{kind}/{phase}/{abrupt}");
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    for (handle, value) in handles.iter().zip(&values) {
                        assert_eq!(vm.heap.weak_value(*handle), Some(*value));
                    }
                    match outcome {
                        Ok(value) if kind == "identity" => assert_eq!(value, values[0]),
                        Ok(value) => {
                            let owner = vm.heap.root(value);
                            vm.collect_now(&program);
                            let Some(super::super::Cell::RegExp { object, meta, .. }) =
                                vm.heap.get(value)
                            else {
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
                        Err(error) => {
                            let atom = vm.intern_atom("kind");
                            let value = vm
                                .own_property(error.thrown_value().unwrap(), atom)
                                .unwrap();
                            assert_eq!(vm.to_string(&program, value).unwrap(), *phase);
                        }
                    }
                    vm.collect_now(&program);
                    for handle in handles {
                        assert!(vm.heap.weak_value(handle).is_none());
                    }
                }
            }
        }
    }
}

/// Values of the pattern, flags and target factories, each rooted until released.
fn factory_values(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    explicit_flags: bool,
    construct: bool,
) -> Vec<Value> {
    let mut values = Vec::new();
    let mut owners = Vec::new();
    for name in [
        Some("pattern"),
        explicit_flags.then_some("flags"),
        construct.then_some("target"),
    ]
    .into_iter()
    .flatten()
    {
        let atom = vm.intern_atom(name);
        let factory = vm.own_property(vm.realm.globals, atom).unwrap();
        let value = vm
            .call_value(&program, factory, Value::UNDEFINED, &[])
            .unwrap();
        values.push(value);
        owners.push(vm.heap.root(value));
    }
    for owner in owners {
        vm.heap.release_root(owner);
    }
    values
}

#[test]
fn regexp_entrypoints_root_receivers_and_arguments_through_callbacks() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (kind, phases) in [
            ("compile", &["input", "flags-string"][..]),
            (
                "format",
                &["source", "source-string", "flags", "flags-string"][..],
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
                ][..],
            ),
            ("exec", &["input", "last-index"][..]),
            ("test", &["input", "exec-get", "exec-call"][..]),
        ] {
            for phase in phases {
                for abrupt in [false, true] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = format!(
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
                    );
                    let program = compile(&source, "regexp-entrypoint-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let mut values = Vec::new();
                    let mut owners = Vec::new();
                    for name in [
                        Some("receiver"),
                        matches!(kind, "compile" | "exec" | "test").then_some("input"),
                        (kind == "compile").then_some("flags"),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        let atom = vm.intern_atom(name);
                        let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                        let value = vm
                            .call_value(&program, factory, Value::UNDEFINED, &[])
                            .unwrap();
                        values.push(value);
                        owners.push(vm.heap.root(value));
                    }
                    for owner in owners {
                        vm.heap.release_root(owner);
                    }
                    let handles = regexp_entrypoint_weak_handles(&vm, &values);
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let outcome = match kind {
                        "compile" => vm.regexp_compile_native(&program, values[0], &values[1..]),
                        "format" => vm.regexp_to_string_native(&program, values[0]),
                        "flags" => vm.regexp_flags_native(&program, values[0]),
                        "exec" => vm.regexp_builtin_exec(&program, values[0], &values[1..]),
                        "test" => vm.regexp_test(&program, values[0], &values[1..]),
                        _ => unreachable!(),
                    };
                    assert_eq!(outcome.is_ok(), !abrupt, "{kind}/{phase}/{abrupt}");
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    for (handle, value) in handles.iter().zip(&values) {
                        assert_eq!(
                            vm.heap.weak_value(*handle),
                            Some(*value),
                            "{kind}/{phase}/{abrupt}"
                        );
                    }
                    match outcome {
                        Ok(value) => {
                            let owner = vm.heap.root(value);
                            vm.collect_now(&program);
                            match kind {
                                "compile" => {
                                    assert_eq!(value, values[0]);
                                    let Some(super::super::Cell::RegExp { meta, .. }) =
                                        vm.heap.get(value)
                                    else {
                                        panic!("compiled receiver retained");
                                    };
                                    let (source, flags) = (&meta.source, meta.flags.text());
                                    assert_eq!(source.units(), &[u16::from(b'a')]);
                                    assert_eq!(flags, "g");
                                }
                                "format" => {
                                    assert_eq!(vm.to_string(&program, value).unwrap(), "/a/g")
                                }
                                "flags" => {
                                    assert_eq!(vm.to_string(&program, value).unwrap(), "dgimsuvy")
                                }
                                "test" => assert_eq!(value, Value::TRUE),
                                "exec" => {
                                    let matched =
                                        vm.get_index(&program, value, Value::number(0.0)).unwrap();
                                    assert_eq!(vm.to_string(&program, matched).unwrap(), "a");
                                }
                                _ => unreachable!(),
                            };
                            vm.heap.release_root(owner);
                        }
                        Err(error) => {
                            let atom = vm.intern_atom("kind");
                            let value = vm
                                .own_property(error.thrown_value().unwrap(), atom)
                                .unwrap();
                            assert_eq!(vm.to_string(&program, value).unwrap(), *phase);
                        }
                    }
                    vm.collect_now(&program);
                    for handle in handles {
                        assert!(vm.heap.weak_value(handle).is_none());
                    }
                }
            }
        }
    }
}

fn regexp_entrypoint_weak_handles(
    vm: &Vm,
    values: &[Value],
) -> Vec<quench_runtime::heap::WeakHandle> {
    let handles = values
        .iter()
        .map(|value| vm.heap.weak_handle(*value).unwrap())
        .collect::<Vec<_>>();
    handles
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
                        let mut vm = Vm::new(TestHost::default().with_test262());
                        let source = format!(
                            r#"
                    function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function receiver(){{return {{[Symbol.toPrimitive](hint){{hit('input');if(hint!=='string')throw {{kind:'input-hint'}};return 'abc';}}}};}}
                    function first(){{return {{[Symbol.toPrimitive](hint){{hit('first');if(hint!==('{kind}'==='substring'?'number':'string'))throw {{kind:'first-hint'}};return '{kind}'==='substring'?1:'X';}}}};}}
                    function second(){{return {{[Symbol.toPrimitive](hint){{hit('second');if(hint!==('{kind}'==='substring'?'number':'string'))throw {{kind:'second-hint'}};return '{kind}'==='substring'?2:'Y';}}}};}}
                "#
                        );
                        let program = compile(&source, "native-dispatch-roots.js").unwrap();
                        vm.execute(&program).unwrap();
                        let mut values = Vec::new();
                        let mut owners = Vec::new();
                        for name in [
                            Some("receiver"),
                            Some("first"),
                            (kind != "anchor").then_some("second"),
                        ]
                        .into_iter()
                        .flatten()
                        {
                            let atom = vm.intern_atom(name);
                            let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                            let value = vm
                                .call_value(&program, factory, Value::UNDEFINED, &[])
                                .unwrap();
                            values.push(value);
                            owners.push(vm.heap.root(value));
                        }
                        if kind != "substring" {
                            for owner in &owners {
                                vm.heap.release_root(*owner);
                            }
                        }
                        let handles = values
                            .iter()
                            .map(|value| vm.heap.weak_handle(*value).unwrap())
                            .collect::<Vec<_>>();
                        let roots = vm.heap.root_count_for_test();
                        let calls = vm.active_call_roots.len();
                        let active_native = vm.host_frame_count();
                        let callee = (entry == "guarded").then(|| {
                            let function = vm.native_with_env(native, Value::UNDEFINED);
                            (function, vm.heap.weak_handle(function).unwrap())
                        });
                        let outcome = match callee {
                            Some((function, _)) => vm.call_native_guarded(
                                &program,
                                native,
                                values[0],
                                &values[1..],
                                function,
                            ),
                            None => vm.call_native(&program, native, values[0], &values[1..]),
                        };
                        assert_eq!(vm.host_frame_count(), active_native);
                        if let Some((function, handle)) = callee {
                            assert_eq!(vm.heap.weak_value(handle), Some(function));
                        }
                        assert_eq!(outcome.is_ok(), !abrupt, "{kind}/{phase}/{abrupt}");
                        assert_eq!(vm.heap.root_count_for_test(), roots);
                        assert_eq!(vm.active_call_roots.len(), calls);
                        for (handle, value) in handles.iter().zip(&values) {
                            assert_eq!(
                                vm.heap.weak_value(*handle),
                                Some(*value),
                                "{kind}/{phase}/{abrupt}"
                            );
                        }
                        match outcome {
                            Ok(value) => {
                                let owner = vm.heap.root(value);
                                vm.collect_now(&program);
                                assert_eq!(
                                    vm.to_string(&program, value).unwrap(),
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
                                assert_eq!(vm.to_string(&program, value).unwrap(), *phase);
                            }
                        }
                        if kind == "substring" {
                            for owner in owners {
                                vm.heap.release_root(owner);
                            }
                        }
                        vm.collect_now(&program);
                        for handle in handles {
                            assert!(vm.heap.weak_value(handle).is_none());
                        }
                        if let Some((_, handle)) = callee {
                            assert!(vm.heap.weak_value(handle).is_none());
                        }
                    }
                }
            }
        }
    }
}
