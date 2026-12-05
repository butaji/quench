//! VM regressions: proxy mutation roots.

use super::*;

#[test]
fn receiver_proxy_writes_root_operands_across_traps() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for symbol in [false, true] {
            for existing in [false, true] {
                for phase in ["accept", "reject", "descriptor-throw", "define-throw"] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = format!(
                        r#"
                    var marker = {{kind:'{phase}'}};
                    function makeOperands() {{
                        var key = {symbol} ? Symbol('entry') : 'entry', receiver = {{tag:41}};
                        if ({existing}) receiver[key] = 99;
                        receiver = new Proxy(receiver, {{getOwnPropertyDescriptor(object, key) {{
                            $262.gc();
                            if (({symbol} ? key.description : key) !== 'entry' || object.tag !== 41) throw 'lost operand';
                            if ('{phase}' === 'descriptor-throw') throw marker;
                            return Reflect.getOwnPropertyDescriptor(object, key);
                        }}, defineProperty(object, key, descriptor) {{
                            $262.gc();
                            if (({symbol} ? key.description : key) !== 'entry' || descriptor.value.rank !== 42
                                || Object.hasOwn(descriptor, 'writable') !== !{existing}) throw 'lost operand';
                            if ('{phase}' === 'define-throw') throw marker;
                            if ('{phase}' === 'reject') return false;
                            return Reflect.defineProperty(object, key, descriptor);
                        }}}});
                        return [{{}}, key, {{rank:42}}, receiver];
                    }}
                "#
                    );
                    let program = compile(&source, "symbol-receiver-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let make = vm.intern_atom("makeOperands");
                    let make = vm.own_property(vm.realm.globals, make).unwrap();
                    let operands = vm
                        .call_value(&program, make, Value::UNDEFINED, &[])
                        .unwrap();
                    let [target, key, value, receiver]: [Value; 4] =
                        vm.array_values(operands).unwrap().try_into().unwrap();
                    let weak = vm.heap.weak_handle(value).unwrap();
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let result = if symbol {
                        vm.set_symbol_property_with_receiver(&program, target, key, value, receiver)
                    } else {
                        let atom = vm.intern_atom("entry");
                        vm.set_property_with_receiver(&program, target, atom, value, receiver)
                    };
                    match phase {
                        "accept" => assert!(result.unwrap()),
                        "reject" => assert!(!result.unwrap()),
                        _ => {
                            let marker = vm.intern_atom("marker");
                            assert_eq!(
                                result.unwrap_err().thrown_value(),
                                vm.own_property(vm.realm.globals, marker)
                            );
                        }
                    }
                    assert_eq!(
                        vm.heap.root_count_for_test(),
                        roots,
                        "{phase}, existing={existing}"
                    );
                    assert_eq!(
                        vm.active_call_roots.len(),
                        calls,
                        "{phase}, existing={existing}"
                    );
                    let rank = vm.intern_atom("rank");
                    assert_eq!(
                        vm.own_property(value, rank),
                        Some(Value::number(42.0)),
                        "{phase}"
                    );
                    vm.collect_now(&program);
                    assert!(
                        vm.heap.weak_value(weak).is_none(),
                        "{phase}, existing={existing}"
                    );
                }
            }
        }
    }
}

#[test]
fn proxy_mutations_root_fresh_operands_and_restore_scopes() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for reflect in [false, true] {
            for prototype in [false, true] {
                for phase in [
                    "success",
                    "getter",
                    "trap",
                    "extensible",
                    "prototype",
                    "reject",
                    "invalid-trap",
                    "fallback",
                    "invariant",
                    "revoked",
                ] {
                    if !prototype && phase == "prototype" {
                        continue;
                    }
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = format!(
                        r#"
                        function operand() {{
                            var raw={{}};
                            if ({prototype} && ('{phase}'==='prototype' || '{phase}'==='invariant')) Object.preventExtensions(raw);
                            var target=new Proxy(raw,{{
                                isExtensible(object) {{$262.gc();if ('{phase}'==='extensible') throw {{kind:'extensible'}};return Reflect.isExtensible(object);}},
                                getPrototypeOf(object) {{$262.gc();if ('{phase}'==='prototype') throw {{kind:'prototype'}};return Reflect.getPrototypeOf(object);}},
                                setPrototypeOf(object,proto) {{$262.gc();return Reflect.setPrototypeOf(object,proto);}},
                                preventExtensions(object) {{$262.gc();return Reflect.preventExtensions(object);}}
                            }});
                            function method() {{$262.gc();if ('{phase}'==='getter') throw {{kind:'getter'}};
                                if ('{phase}'==='invalid-trap') return 1;
                                if ('{phase}'==='fallback') return null;
                                return function(object,proto) {{$262.gc();if ('{phase}'==='trap') throw {{kind:'trap'}};
                                    if ('{phase}'==='reject') return false;
                                    if ('{phase}'==='invariant' || '{phase}'==='prototype' || '{phase}'==='extensible') return true;
                                    return {prototype} ? Reflect.setPrototypeOf(object,proto) : Reflect.preventExtensions(object);
                                }};
                            }}
                            if ('{phase}'==='revoked') {{var revocable=Proxy.revocable(target,{{}});revocable.revoke();return revocable.proxy;}}
                            return new Proxy(target,{{get setPrototypeOf() {{return method();}},get preventExtensions() {{return method();}}}});
                        }}
                    "#
                    );
                    let program = compile(&source, "proxy-mutation-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let atom = vm.intern_atom("operand");
                    let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                    let target = vm
                        .call_value(&program, factory, Value::UNDEFINED, &[])
                        .unwrap();
                    let target_handle = vm.heap.weak_handle(target).unwrap();
                    let proto = if prototype {
                        let proto = vm.object();
                        vm.set_named(&program, proto, "rank", Value::number(42.0))
                            .unwrap();
                        proto
                    } else {
                        Value::NULL
                    };
                    let proto_handle = vm.heap.weak_handle(proto);
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let native = proxy_mutation_native(reflect, prototype);
                    let args = if prototype {
                        vec![target, proto]
                    } else {
                        vec![target]
                    };
                    let result = if reflect {
                        vm.call_reflect_native(&program, native, &args)
                    } else {
                        vm.call_object_native(&program, native, &args)
                    };
                    let success = phase == "success" || phase == "fallback";
                    assert_eq!(
                        result.is_ok(),
                        success || (reflect && phase == "reject"),
                        "reflect={reflect} prototype={prototype} {phase}"
                    );
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    match result {
                        Ok(result) => {
                            assert_eq!(
                                result,
                                if reflect {
                                    Vm::integrity_bool(success)
                                } else {
                                    target
                                }
                            );
                            assert_eq!(
                                vm.heap.weak_value(target_handle),
                                Some(target),
                                "reflect={reflect} prototype={prototype} {phase}"
                            );
                            if prototype {
                                assert_eq!(vm.heap.weak_value(proto_handle.unwrap()), Some(proto));
                                let rank = vm.intern_atom("rank");
                                assert_eq!(vm.own_property(proto, rank), Some(Value::number(42.0)));
                                if success {
                                    let raw = vm.proxy_target(target);
                                    assert_eq!(vm.object_data(raw).unwrap().proto(), proto);
                                }
                            } else if success {
                                let raw = vm.proxy_target(target);
                                assert!(!vm.object_data(raw).unwrap().is_extensible());
                            }
                        }
                        Err(error) => {
                            if matches!(phase, "reject" | "invalid-trap" | "invariant" | "revoked")
                            {
                                assert!(vm.format_error(&program, &error).contains("TypeError"));
                            } else {
                                let atom = vm.intern_atom("kind");
                                let kind = vm
                                    .own_property(error.thrown_value().unwrap(), atom)
                                    .unwrap();
                                assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
                            }
                        }
                    }
                    vm.collect_now(&program);
                    assert!(vm.heap.weak_value(target_handle).is_none());
                    if let Some(proto_handle) = proto_handle {
                        assert!(
                            vm.heap.weak_value(proto_handle).is_none(),
                            "reflect={reflect} prototype={prototype} {phase}"
                        );
                    }
                }
            }
        }
    }
}

fn proxy_mutation_native(reflect: bool, prototype: bool) -> Native {
    let native = match (reflect, prototype) {
        (false, false) => Native::ObjectPreventExtensions,
        (false, true) => Native::ObjectSetPrototypeOf,
        (true, false) => Native::ReflectPreventExtensions,
        (true, true) => Native::ReflectSetPrototypeOf,
    };
    native
}

#[test]
fn proxy_invocations_root_fresh_operands_and_restore_scopes() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for construct in [false, true] {
            for phase in [
                "success",
                "fallback",
                "getter",
                "trap",
                "invalid-trap",
                "primitive-result",
                "revoked",
            ] {
                if !construct && phase == "primitive-result" {
                    continue;
                }
                let mut vm = Vm::new(TestHost::default().with_test262());
                let method = if construct { "construct" } else { "apply" };
                let source = format!(
                    r#"
                    function operand() {{
                        function target(arg) {{ $262.gc(); return {{rank:42,arg:arg,receiver:this}}; }}
                        var handler={{get {method}() {{
                            $262.gc();
                            if ('{phase}'==='getter') throw {{kind:'getter'}};
                            if ('{phase}'==='fallback') return null;
                            if ('{phase}'==='invalid-trap') return 1;
                            return function(target,second,third) {{
                                $262.gc();
                                if ('{phase}'==='trap') throw {{kind:'trap'}};
                                if ('{phase}'==='primitive-result') return 1;
                                return {{rank:42,arg:{construct} ? second[0] : third[0],receiver:{construct} ? third : second}};
                            }};
                        }}}};
                        if ('{phase}'==='revoked') {{var r=Proxy.revocable(target,handler);r.revoke();return r.proxy;}}
                        return new Proxy(target,handler);
                    }}
                "#
                );
                let program = compile(&source, "proxy-invocation-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let atom = vm.intern_atom("operand");
                let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                let proxy = vm
                    .call_value(&program, factory, Value::UNDEFINED, &[])
                    .unwrap();
                let receiver = vm.object();
                vm.set_named(&program, receiver, "rank", Value::number(46.0))
                    .unwrap();
                let arg = vm.object();
                vm.set_named(&program, arg, "rank", Value::number(47.0))
                    .unwrap();
                let handles =
                    [proxy, receiver, arg].map(|value| vm.heap.weak_handle(value).unwrap());
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let result = if construct {
                    vm.proxy_construct(&program, proxy, proxy, &[arg])
                } else {
                    vm.proxy_call(&program, proxy, receiver, &[arg])
                };
                assert_eq!(
                    result.is_ok(),
                    matches!(phase, "success" | "fallback"),
                    "construct={construct} {phase}"
                );
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                let result_handle = match result {
                    Ok(result) => {
                        assert_eq!(
                            vm.heap.weak_value(handles[0]),
                            Some(proxy),
                            "construct={construct} {phase}"
                        );
                        assert_eq!(vm.heap.weak_value(handles[2]), Some(arg));
                        let rank = vm.intern_atom("rank");
                        assert_eq!(vm.own_property(result, rank), Some(Value::number(42.0)));
                        assert_eq!(vm.own_property(arg, rank), Some(Value::number(47.0)));
                        let atom = vm.intern_atom("arg");
                        assert_eq!(vm.own_property(result, atom), Some(arg));
                        if !construct || phase == "success" {
                            let atom = vm.intern_atom("receiver");
                            assert_eq!(
                                vm.own_property(result, atom),
                                Some(if construct { proxy } else { receiver })
                            );
                            if !construct {
                                assert_eq!(
                                    vm.own_property(receiver, rank),
                                    Some(Value::number(46.0))
                                );
                            }
                        }
                        Some(vm.heap.weak_handle(result).unwrap())
                    }
                    Err(error) => {
                        if matches!(phase, "getter" | "trap") {
                            let atom = vm.intern_atom("kind");
                            let kind = vm
                                .own_property(error.thrown_value().unwrap(), atom)
                                .unwrap();
                            assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
                        } else {
                            assert!(
                                vm.format_error(&program, &error).contains("TypeError"),
                                "construct={construct} {phase}: {}",
                                vm.format_error(&program, &error)
                            );
                        }
                        None
                    }
                };
                vm.collect_now(&program);
                for handle in handles {
                    assert!(
                        vm.heap.weak_value(handle).is_none(),
                        "construct={construct} {phase}"
                    );
                }
                if let Some(handle) = result_handle {
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}
