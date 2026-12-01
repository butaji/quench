//! VM regressions: integrity and builder roots.

use super::*;

#[test]
fn integrity_operation_roots_release_after_each_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for freeze in [false, true] {
            for test in [false, true] {
                let phases: &[&str] = if test {
                    &[
                        "success",
                        "extensible",
                        "extensible-lookup-throw",
                        "extensible-call-throw",
                        "keys-lookup-throw",
                        "keys-call-throw",
                        "descriptor-lookup-throw",
                        "descriptor-call-throw",
                        "configurable",
                        "writable",
                        "primitive",
                        "revoked",
                    ]
                } else {
                    &[
                        "success",
                        "prevent-lookup-throw",
                        "prevent-call-throw",
                        "prevent-false",
                        "keys-lookup-throw",
                        "keys-call-throw",
                        "descriptor-lookup-throw",
                        "descriptor-call-throw",
                        "define-lookup-throw",
                        "define-call-throw",
                        "define-false",
                        "primitive",
                        "revoked",
                    ]
                };
                for &phase in phases {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = format!(
                        r#"
                        var marker = {{rank:42}};
                        function factory() {{
                            if ('{phase}' === 'primitive') return 1;
                            var target = {{alpha:42, beta:43}};
                            if ({test} && '{phase}' !== 'extensible') {{
                                Object.defineProperty(target, 'alpha', {{configurable:'{phase}' === 'configurable', writable:!{freeze} || '{phase}' === 'writable'}});
                                Object.defineProperty(target, 'beta', {{configurable:false, writable:!{freeze}}});
                                Object.preventExtensions(target);
                            }}
                            var handler = {{
                                get preventExtensions() {{$262.gc(); if ('{phase}' === 'prevent-lookup-throw') throw marker;
                                    return function(t) {{$262.gc(); if ('{phase}' === 'prevent-call-throw') throw marker;
                                        if ('{phase}' === 'prevent-false') return false;
                                        return Reflect.preventExtensions(t);
                                    }};
                                }},
                                get isExtensible() {{$262.gc(); if ('{phase}' === 'extensible-lookup-throw') throw marker;
                                    return function(t) {{$262.gc(); if ('{phase}' === 'extensible-call-throw') throw marker; return Reflect.isExtensible(t);}};
                                }},
                                get ownKeys() {{$262.gc(); if ('{phase}' === 'keys-lookup-throw') throw marker;
                                    return function(t) {{$262.gc(); if ('{phase}' === 'keys-call-throw') throw marker; return ['al' + 'pha', 'be' + 'ta'];}};
                                }},
                                get getOwnPropertyDescriptor() {{$262.gc(); if ('{phase}' === 'descriptor-lookup-throw') throw marker;
                                    return function(t,k) {{$262.gc(); if ('{phase}' === 'descriptor-call-throw') throw marker; return Reflect.getOwnPropertyDescriptor(t,k);}};
                                }},
                                get defineProperty() {{$262.gc(); if ('{phase}' === 'define-lookup-throw') throw marker;
                                    return function(t,k,d) {{$262.gc(); if ('{phase}' === 'define-call-throw') throw marker;
                                        if ('{phase}' === 'define-false') return false;
                                        return Reflect.defineProperty(t,k,d);
                                    }};
                                }}
                            }};
                            if ('{phase}' === 'revoked') {{var revocable = Proxy.revocable(target, handler); revocable.revoke(); return revocable.proxy;}}
                            return new Proxy(target, handler);
                        }}
                    "#
                    );
                    let program = compile(&source, "integrity-root-lifecycle.js").unwrap();
                    vm.execute(&program).unwrap();
                    let atom = vm.intern_atom("factory");
                    let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                    let object = vm
                        .call_value(&program, factory, Value::UNDEFINED, &[])
                        .unwrap();
                    let weak = vm.heap.weak_handle(object);
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let outcome = if test {
                        vm.object_is_integrity_level(&program, &[object], freeze)
                    } else {
                        vm.object_set_integrity(&program, &[object], freeze)
                    };
                    let descriptor_skipped = !test && !freeze && phase.starts_with("descriptor-");
                    let fails = phase.ends_with("-throw") && !descriptor_skipped
                        || phase == "revoked"
                        || phase == "prevent-false"
                        || phase == "define-false";
                    assert_eq!(
                        outcome.is_err(),
                        fails,
                        "test={test} freeze={freeze} phase={phase}"
                    );
                    if let Err(error) = outcome {
                        if phase.ends_with("-throw") {
                            let atom = vm.intern_atom("marker");
                            assert_eq!(
                                error.thrown_value(),
                                vm.own_property(vm.realm.globals, atom)
                            );
                        }
                    } else if test {
                        let expected = phase != "extensible"
                            && phase != "configurable"
                            && !(freeze && phase == "writable");
                        assert_eq!(outcome.unwrap(), Vm::integrity_bool(expected), "{phase}");
                    } else {
                        assert_eq!(outcome.unwrap(), object);
                    }
                    assert_eq!(
                        vm.heap.root_count_for_test(),
                        roots,
                        "test={test} freeze={freeze} phase={phase}"
                    );
                    assert_eq!(vm.active_call_roots.len(), calls);
                    if let Some(weak) = weak {
                        vm.collect_now(&program);
                        assert!(
                            vm.heap.weak_value(weak).is_none(),
                            "test={test} freeze={freeze} phase={phase}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn from_entries_roots_release_after_iterator_and_entry_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "success",
            "next-getter",
            "next",
            "done",
            "value",
            "entry",
            "key",
            "entry-value",
            "convert",
        ] {
            let mut vm = Vm::new(TestHost::default().with_test262());
            let source = format!(
                r#"
                var source = {{[Symbol.iterator]() {{var index = 0; return {{
                    get next() {{$262.gc(); if ('{phase}' === 'next-getter') throw {{kind:'{phase}'}};
                        return function() {{$262.gc(); if ('{phase}' === 'next') throw {{kind:'{phase}'}};
                            if (index++) return {{done:true}};
                            return {{get done() {{$262.gc(); if ('{phase}' === 'done') throw {{kind:'{phase}'}}; return false;}},
                                get value() {{$262.gc(); if ('{phase}' === 'value') throw {{kind:'{phase}'}};
                                    if ('{phase}' === 'entry') return 1;
                                    return {{get 0() {{$262.gc(); if ('{phase}' === 'key') throw {{kind:'{phase}'}};
                                        return {{[Symbol.toPrimitive]() {{$262.gc(); if ('{phase}' === 'convert') throw {{kind:'{phase}'}}; return '__proto__';}}}};}},
                                        get 1() {{$262.gc(); if ('{phase}' === 'entry-value') throw {{kind:'{phase}'}}; return {{rank:42}};}}}};}}
                            }};
                        }};
                    }},
                    get return() {{$262.gc(); return function() {{$262.gc(); throw {{kind:'close'}};}};}}
                }};}}}};
            "#
            );
            let program = compile(&source, "from-entries-roots.js").unwrap();
            vm.execute(&program).unwrap();
            let atom = vm.intern_atom("source");
            let source = vm.own_property(vm.realm.globals, atom).unwrap();
            let roots = vm.heap.root_count_for_test();
            let calls = vm.active_call_roots.len();
            let result = vm.object_from_entries(&program, source);
            assert_eq!(result.is_err(), phase != "success", "{phase}");
            assert_eq!(vm.heap.root_count_for_test(), roots);
            assert_eq!(vm.active_call_roots.len(), calls);
            match result {
                Ok(result) => {
                    let weak = vm.heap.weak_handle(result).unwrap();
                    vm.collect_now(&program);
                    assert!(vm.heap.weak_value(weak).is_none());
                }
                Err(error) if phase != "entry" => {
                    let error = error.thrown_value().unwrap();
                    let atom = vm.intern_atom("kind");
                    let kind = vm.own_property(error, atom).unwrap();
                    assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
                }
                Err(error) => assert!(vm.format_error(&program, &error).contains("TypeError")),
            }
        }
    }
}

#[test]
fn group_by_roots_release_after_iterator_and_callback_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for kind in [
            super::super::GroupByKind::Object,
            super::super::GroupByKind::Map,
        ] {
            for phase in [
                "success",
                "next-getter",
                "next",
                "done",
                "value",
                "callback",
                "key",
            ] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = format!(
                    r#"
                    var source = {{[Symbol.iterator]() {{var index = 0; return {{
                        get next() {{$262.gc(); if ('{phase}' === 'next-getter') throw {{kind:'next-getter'}}; return function() {{
                            $262.gc(); if ('{phase}' === 'next') throw {{kind:'next'}};
                            if (index++) return {{done:true}};
                            return {{get done() {{$262.gc(); if ('{phase}' === 'done') throw {{kind:'done'}}; return false;}},
                                get value() {{$262.gc(); if ('{phase}' === 'value') throw {{kind:'value'}}; return {{rank:42}};}}}};
                        }};}},
                        get return() {{$262.gc(); return function() {{$262.gc(); throw {{kind:'close'}};}};}}
                    }};}}}};
                    var callback = function(value) {{$262.gc(); if ('{phase}' === 'callback') throw {{kind:'callback'}};
                        return {{[Symbol.toPrimitive]() {{$262.gc(); if ('{phase}' === 'key') throw {{kind:'key'}}; return 'group';}}}};}};
                "#
                );
                let program = compile(&source, "group-by-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let (source, callback) = group_by_source_and_callback(&mut vm);
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let result = vm.group_by(&program, &[source, callback], kind);
                let fails = phase != "success"
                    && !(phase == "key" && matches!(kind, super::super::GroupByKind::Map));
                assert_eq!(result.is_err(), fails, "{phase}");
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                if let Ok(result) = result {
                    let weak = vm.heap.weak_handle(result).unwrap();
                    vm.collect_now(&program);
                    assert!(vm.heap.weak_value(weak).is_none());
                } else if let Err(error) = result {
                    let error = error.thrown_value().unwrap();
                    let kind_atom = vm.intern_atom("kind");
                    let value = vm.own_property(error, kind_atom).unwrap();
                    assert_eq!(vm.to_string(&program, value).unwrap(), phase);
                }
            }
        }
    }
}

fn group_by_source_and_callback(vm: &mut Vm) -> (Value, Value) {
    let source_atom = vm.intern_atom("source");
    let source = vm.own_property(vm.realm.globals, source_atom).unwrap();
    let callback_atom = vm.intern_atom("callback");
    let callback = vm.own_property(vm.realm.globals, callback_atom).unwrap();
    (source, callback)
}
