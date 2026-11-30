//! VM regressions: constructor roots.

use super::*;

#[test]
fn dynamic_constructor_roots_release_after_prototype_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for native in [
            Native::Function,
            Native::AsyncFunction,
            Native::GeneratorFunction,
            Native::AsyncGeneratorFunction,
        ] {
            for (action, fails, intrinsic) in [
                ("return prototype", false, false),
                ("return null", false, true),
                ("throw new Error('prototype')", true, false),
            ] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let program = compile(&format!("var prototype = {{rank:42}}; var target = new Proxy(function Target() {{}}, {{get(object, key, receiver) {{if (key === 'prototype') {{$262.gc(); {action}}} return Reflect.get(object, key, receiver);}}}});"), "dynamic-constructor-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let target_atom = vm.intern_atom("target");
                let target = vm.own_property(vm.realm.globals, target_atom).unwrap();
                let prototype_atom = vm.prototype_atom();
                let prototype = if intrinsic {
                    vm.realm.intrinsics.builtin_prototypes[&(vm.realm.globals, native)]
                } else {
                    vm.own_property(vm.realm.globals, prototype_atom).unwrap()
                };
                let constructor = vm.native_value(native);
                let argument = vm.heap.alloc_string("return 42".into());
                let weak_argument = vm.heap.weak_handle(argument).unwrap();
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let result = vm.construct_value_with_new_target(
                    &program,
                    constructor,
                    target,
                    &[argument],
                );
                assert_eq!(result.is_err(), fails);
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                let weak_result = result.ok().map(|result| {
                    assert!(vm.is_function(result));
                    assert_eq!(vm.object_data(result).unwrap().proto(), prototype);
                    vm.heap.weak_handle(result).unwrap()
                });
                vm.collect_now(&program);
                assert!(vm.heap.weak_value(weak_argument).is_none());
                if let Some(result) = weak_result {
                    assert!(vm.heap.weak_value(result).is_none());
                }
            }
        }
    }
}

#[test]
fn error_constructor_and_call_scopes_release_after_coercion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for native in [
            Native::Error,
            Native::EvalError,
            Native::RangeError,
            Native::ReferenceError,
            Native::SyntaxError,
            Native::TypeError,
            Native::URIError,
            Native::SuppressedError,
        ] {
            for (setup, fails) in [
                (
                    "var message = {toString() {$262.gc(); return 'message'}}; var options = {get cause() {$262.gc(); return {rank: 7}}};",
                    false,
                ),
                (
                    "var message = {toString() {$262.gc(); throw new Error('message')}}; var options;",
                    true,
                ),
                (
                    "var message; var options = {get cause() {$262.gc(); throw new Error('cause')}};",
                    true,
                ),
            ] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let program = compile(setup, "error-root-scope.js").unwrap();
                vm.execute(&program).unwrap();
                let message_atom = vm.intern_atom("message");
                let message = vm.own_property(vm.realm.globals, message_atom).unwrap();
                let options_atom = vm.intern_atom("options");
                let options = vm.own_property(vm.realm.globals, options_atom).unwrap();
                let args = if native == Native::SuppressedError {
                    vec![Value::UNDEFINED, Value::UNDEFINED, message]
                } else {
                    vec![message, options]
                };
                for with_new_target in [false, true] {
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let result = if with_new_target {
                        let new_target = vm.native_value(native);
                        vm.construct_error_with_new_target(&program, native, &args, new_target)
                    } else {
                        vm.construct_error_native(&program, native, &args)
                    };
                    assert_eq!(
                        result.is_err(),
                        fails && (native != Native::SuppressedError || !message.is_undefined())
                    );
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    if let Ok(value) = result {
                        let handle = vm.heap.weak_handle(value).unwrap();
                        vm.collect_now(&program);
                        assert!(vm.heap.weak_value(handle).is_none());
                    }
                }
            }
        }
        for fails in [false, true] {
            let mut vm = Vm::new(TestHost::default().with_test262());
            let action = if fails {
                "throw new Error('prototype')"
            } else {
                "return {}"
            };
            let program = compile(&format!("var constructor = new Proxy(function C(value) {{$262.gc(); this.answer = value.answer;}}, {{get(target, key, receiver) {{if (key === 'prototype') {{$262.gc(); {action}}} return Reflect.get(target, key, receiver);}}}});"), "construct-scope.js").unwrap();
            vm.execute(&program).unwrap();
            let atom = vm.intern_atom("constructor");
            let constructor = vm.own_property(vm.realm.globals, atom).unwrap();
            let argument = vm.object();
            vm.set_named(&program, argument, "answer", Value::number(42.0))
                .unwrap();
            let weak = vm.heap.weak_handle(argument).unwrap();
            let roots = vm.heap.root_count_for_test();
            let calls = vm.active_call_roots.len();
            let result = vm.construct_value(&program, constructor, &[argument]);
            assert_eq!(result.is_err(), fails);
            assert_eq!(vm.heap.root_count_for_test(), roots);
            assert_eq!(vm.active_call_roots.len(), calls);
            if let Ok(result) = result {
                let atom = vm.intern_atom("answer");
                assert_eq!(vm.own_property(result, atom), Some(Value::number(42.0)));
            }
            vm.collect_now(&program);
            assert!(vm.heap.weak_value(weak).is_none());
        }
    }
}

#[test]
fn error_new_target_roots_release_after_prototype_success_and_throw() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for native in [
            Native::Error,
            Native::EvalError,
            Native::RangeError,
            Native::ReferenceError,
            Native::SyntaxError,
            Native::TypeError,
            Native::URIError,
            Native::SuppressedError,
            Native::AggregateError,
        ] {
            for fails in [false, true] {
                let action = if fails { "throw 37" } else { "return {}" };
                let source = format!(
                    "var target = new Proxy(function Target() {{}}, {{get(t, k, r) {{if(k === 'prototype') {{$262.gc(); {action};}} return Reflect.get(t, k, r);}}}}); function coerce() {{$262.gc(); return 'message';}}"
                );
                let program = compile(&source, "error-new-target-roots.js").unwrap();
                let mut vm = Vm::new(TestHost::default().with_test262());
                vm.execute(&program).unwrap();
                let target_atom = vm.intern_atom("target");
                let target = vm.own_property(vm.realm.globals, target_atom).unwrap();
                let coerce_atom = vm.intern_atom("coerce");
                let coerce = vm.own_property(vm.realm.globals, coerce_atom).unwrap();
                let message = vm.object();
                vm.set_named(&program, message, "toString", coerce).unwrap();
                let cause = vm.object();
                let options = vm.object();
                vm.set_named(&program, options, "cause", cause).unwrap();
                let args = match native {
                    Native::AggregateError => vec![vm.new_array(vec![cause]), message, options],
                    Native::SuppressedError => vec![cause, options, message],
                    _ => vec![message, options],
                };
                let weak = args
                    .iter()
                    .map(|value| vm.heap.weak_handle(*value).unwrap())
                    .collect::<Vec<_>>();
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let constructor = vm.native_value(native);
                let result =
                    vm.construct_value_with_new_target(&program, constructor, target, &args);
                assert_eq!(result.is_err(), fails);
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                let result = result.ok().map(|value| vm.heap.weak_handle(value).unwrap());
                vm.collect_now(&program);
                assert!(
                    weak.into_iter()
                        .all(|value| vm.heap.weak_value(value).is_none())
                );
                if let Some(value) = result {
                    assert!(vm.heap.weak_value(value).is_none());
                }
            }
        }
    }
}

#[test]
fn spread_and_aggregate_roots_release_after_guest_failures() {
    let cases = [
        (
            "var source = [{rank: 1}]; var message; var options;",
            false,
            false,
        ),
        (
            "var source = {[Symbol.iterator]() {return {get next() {$262.gc(); throw new Error('next')}}}}; var message; var options;",
            true,
            true,
        ),
        (
            "var source = {[Symbol.iterator]() {return {next() {$262.gc(); throw new Error('next')}}}}; var message; var options;",
            true,
            true,
        ),
        (
            "var source = {[Symbol.iterator]() {return {next() {return {get done() {$262.gc(); throw new Error('done')}}}}}}; var message; var options;",
            true,
            true,
        ),
        (
            "var source = {[Symbol.iterator]() {return {next() {return {done: false, get value() {$262.gc(); throw new Error('value')}}}}}}; var message; var options;",
            true,
            true,
        ),
        (
            "var source = [{rank: 1}]; var message = {toString() {$262.gc(); throw new Error('message')}}; var options;",
            false,
            true,
        ),
        (
            "var source = [{rank: 1}]; var message; var options = new Proxy({}, {has() {$262.gc(); throw new Error('has')}});",
            false,
            true,
        ),
        (
            "var source = [{rank: 1}]; var message; var options = {get cause() {$262.gc(); throw new Error('cause')}};",
            false,
            true,
        ),
    ];
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (setup, spread_fails, aggregate_fails) in cases {
            for aggregate in [false, true] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let program = compile(setup, "spread-aggregate-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let mut args = Vec::new();
                for name in ["source", "message", "options", "AggregateError"] {
                    let atom = vm.intern_atom(name);
                    args.push(vm.own_property(vm.realm.globals, atom).unwrap());
                }
                let roots = vm.heap.root_count_for_test();
                let result = if aggregate {
                    vm.construct_aggregate_error(&program, &args[..3], args[3])
                } else {
                    let array = vm.new_array(Vec::new());
                    vm.spread_into_array(&program, array, args[0])
                        .map(|()| array)
                };
                assert_eq!(
                    result.is_err(),
                    if aggregate {
                        aggregate_fails
                    } else {
                        spread_fails
                    }
                );
                assert_eq!(vm.heap.root_count_for_test(), roots);
                if let Ok(value) = result {
                    let handle = vm.heap.weak_handle(value).unwrap();
                    vm.collect_now(&program);
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}

#[test]
fn error_data_survives_collection_without_retaining_dead_errors() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for kind in [
            Native::Error,
            Native::TypeError,
            Native::AggregateError,
            Native::SuppressedError,
        ] {
            let mut vm = Vm::new(TestHost::default());
            let program = compile("", "error-data-roots.js").unwrap();
            vm.initialize(&program).unwrap();
            let roots = vm.heap.root_count_for_test();
            let error = vm.construct_error_native(&program, kind, &[]).unwrap();
            assert!(vm.error_is_error(error));
            let root = vm.heap.root(error);
            assert!(matches!(
                vm.embedding_builtin_data(root),
                Ok(Some(crate::BuiltinData::Error))
            ));
            let weak = vm.heap.weak_handle(error).unwrap();
            vm.collect_now(&program);
            let error = vm.heap.root_value(root).unwrap();
            assert!(vm.error_is_error(error));
            assert!(matches!(
                vm.embedding_builtin_data(root),
                Ok(Some(crate::BuiltinData::Error))
            ));
            let clone = vm
                .heap
                .alloc_object(vm.object_data(error).unwrap().clone());
            assert!(vm.error_is_error(clone));
            vm.heap.release_root(root);
            vm.collect_now(&program);
            assert!(vm.heap.weak_value(weak).is_none());
            assert_eq!(vm.heap.root_count_for_test(), roots);
            let plain = vm.object();
            assert!(!vm.error_is_error(plain));
        }
        let mut vm = Vm::new(TestHost::default());
        let program = compile("", "error-data-internal.js").unwrap();
        vm.initialize(&program).unwrap();
        let exhausted = vm.stack_exhaustion_error().thrown_value().unwrap();
        assert!(vm.error_is_error(exhausted));
        let aggregate = vm.aggregate_error(&program, vec![]).unwrap();
        assert!(vm.error_is_error(aggregate));
    }
}

#[test]
fn aggregate_native_roots_restore_after_reject_callbacks_throw() {
    use super::super::promise::AggregateMode;
    let cases = [
        (
            AggregateMode::All,
            "get resolve() {$262.gc(); throw 'resolve';}",
            "[]",
        ),
        (
            AggregateMode::All,
            "get resolve() {return value => value;}",
            "({get [Symbol.iterator]() {$262.gc(); throw 'iterator';}})",
        ),
        (
            AggregateMode::All,
            "get resolve() {return value => value;}",
            "({[Symbol.iterator]() {return {next() {$262.gc(); throw 'next';}};}})",
        ),
        (
            AggregateMode::All,
            "get resolve() {return value => value;}",
            "({[Symbol.iterator]() {return {next() {return {get done() {$262.gc(); throw 'done';}};}};}})",
        ),
        (
            AggregateMode::All,
            "get resolve() {return value => value;}",
            "({[Symbol.iterator]() {return {next() {return {done:false, get value() {$262.gc(); throw 'value';}};}};}})",
        ),
        (
            AggregateMode::All,
            "get resolve() {return function() {$262.gc(); throw {rank:42};};}",
            "({[Symbol.iterator]() {return {next() {return {done:false,value:1};}, return() {$262.gc(); throw 'close';}};}})",
        ),
        (
            AggregateMode::AllSettled,
            "get resolve() {return function() {return {get then() {$262.gc(); throw {rank:42};}};};}",
            "[1]",
        ),
        (
            AggregateMode::Any,
            "get resolve() {return function() {return {then() {$262.gc(); throw {rank:42};}};};}",
            "[1]",
        ),
        (
            AggregateMode::AllKeyed,
            "get resolve() {return value => value;}",
            "new Proxy({}, {ownKeys() {return ['entry'];}, getOwnPropertyDescriptor() {$262.gc(); throw 'descriptor';}})",
        ),
        (
            AggregateMode::AllSettledKeyed,
            "get resolve() {return value => value;}",
            "({get first() {return {rank:42};}, get last() {$262.gc(); throw 'read';}})",
        ),
    ];
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (mode, resolve, input) in cases {
            let mut vm = Vm::new(TestHost::default().with_test262());
            let setup = format!(
                "function Constructor(executor) {{executor(function() {{}}, function() {{$262.gc(); throw 'reject';}}); return {{}};}} Object.defineProperty(Constructor, 'resolve', Object.getOwnPropertyDescriptor({{{resolve}}}, 'resolve')); function create() {{return {input};}}"
            );
            let program = compile(&setup, "aggregate-root-errors.js").unwrap();
            vm.execute(&program).unwrap();
            let atom = vm.intern_atom("Constructor");
            let constructor = vm.own_property(vm.realm.globals, atom).unwrap();
            let atom = vm.intern_atom("create");
            let factory = vm.own_property(vm.realm.globals, atom).unwrap();
            let input = vm
                .call_value(&program, factory, Value::UNDEFINED, &[])
                .unwrap();
            let roots = vm.heap.root_count_for_test();
            let incoming = vm.active_call_roots.len();
            assert!(
                vm.promise_aggregate(&program, constructor, &[input], mode)
                    .is_err(),
                "{setup}"
            );
            assert_eq!(vm.heap.root_count_for_test(), roots, "{setup}");
            assert_eq!(vm.active_call_roots.len(), incoming, "{setup}");
        }
    }
}
