//! VM regressions: json and error roots.

use super::*;

#[test]
fn json_revival_roots_release_after_each_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "reviver-throw",
            "get-throw",
            "keys-throw",
            "descriptor-throw",
            "is-array-throw",
            "length-throw",
            "define-throw",
            "delete-throw",
            "success",
        ] {
            let mut vm = Vm::new(TestHost::default().with_test262());
            let source = format!(
                r#"
                var marker = {{kind:'{phase}'}};
                var revive = function(key,value) {{
                    $262.gc();
                    if (key === 'first') {{
                        if ('{phase}' === 'get-throw') this.target = {{get entry() {{$262.gc(); throw marker;}}}};
                        if ('{phase}' === 'keys-throw') this.target = new Proxy({{}}, {{ownKeys() {{$262.gc(); throw marker;}}}});
                        if ('{phase}' === 'descriptor-throw') this.target = new Proxy({{entry:1}}, {{getOwnPropertyDescriptor() {{$262.gc(); throw marker;}}}});
                        if ('{phase}' === 'is-array-throw') {{var revoked = Proxy.revocable({{}},{{}}); revoked.revoke(); this.target = revoked.proxy;}}
                        if ('{phase}' === 'length-throw') this.target = new Proxy([], {{get(object,key) {{$262.gc(); if (key === 'length') throw marker; return Reflect.get(object,key);}}}});
                        if ('{phase}' === 'define-throw') this.target = new Proxy({{entry:1}}, {{defineProperty() {{$262.gc(); throw marker;}}}});
                        if ('{phase}' === 'delete-throw') this.target = new Proxy({{entry:1}}, {{deleteProperty() {{$262.gc(); throw marker;}}}});
                    }}
                    if (key === 'entry') {{
                        if ('{phase}' === 'reviver-throw') throw marker;
                        if ('{phase}' === 'delete-throw') return undefined;
                        return {{rank:42}};
                    }}
                    return value;
                }};
            "#
            );
            let program = compile(&source, "json-revival-roots.js").unwrap();
            vm.execute(&program).unwrap();
            let values = ["revive", "marker"].map(|name| {
                let atom = vm.intern_atom(name);
                vm.own_property(vm.realm.globals, atom).unwrap()
            });
            let text = vm.heap.alloc_string(
                r#"{"first":0,"target":{"entry":1}}"#.into(),
            );
            let roots = vm.heap.root_count_for_test();
            let calls = vm.active_call_roots.len();
            let result = vm.json_parse(&program, &[text, values[0]]);
            let weak = match phase {
                "success" => {
                    let result = result.unwrap();
                    let target = vm.intern_atom("target");
                    let target = vm.own_property(result, target).unwrap();
                    let entry = vm.intern_atom("entry");
                    let entry = vm.own_property(target, entry).unwrap();
                    let rank = vm.intern_atom("rank");
                    assert_eq!(vm.own_property(entry, rank), Some(Value::number(42.0)));
                    Some(vm.heap.weak_handle(result).unwrap())
                }
                "is-array-throw" => {
                    let error = result.unwrap_err();
                    assert!(vm.format_error(&program, &error).contains("TypeError"));
                    None
                }
                _ => {
                    assert_eq!(
                        result.unwrap_err().thrown_value(),
                        Some(values[1]),
                        "{phase}"
                    );
                    None
                }
            };
            assert_eq!(vm.heap.root_count_for_test(), roots, "{phase}");
            assert_eq!(vm.active_call_roots.len(), calls, "{phase}");
            vm.collect_now(&program);
            if let Some(weak) = weak {
                assert!(vm.heap.weak_value(weak).is_none());
            }
        }
    }
}

#[test]
fn error_stack_setter_roots_release_after_each_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "missing",
            "data",
            "accessor",
            "empty-accessor",
            "getter-only",
            "readonly",
            "nonextensible",
            "home",
            "primitive",
            "nonstring",
            "descriptor-lookup-throw",
            "descriptor-call-throw",
            "define-lookup-throw",
            "define-call-throw",
            "define-false",
            "set-false",
            "set-call-throw",
            "accessor-throw",
        ] {
            let mut vm = Vm::new(TestHost::default().with_test262());
            let source = format!(
                r#"
                var marker = {{rank:42}};
                function factory() {{
                    if ('{phase}' === 'home') return Error.prototype;
                    if ('{phase}' === 'primitive') return 1;
                    var target = {{}};
                    if ('{phase}' === 'data' || '{phase}' === 'readonly' || '{phase}'.startsWith('set-'))
                        Object.defineProperty(target, 'stack', {{value:'old', writable:'{phase}' !== 'readonly', configurable:true}});
                    if ('{phase}' === 'accessor' || '{phase}' === 'accessor-throw')
                        Object.defineProperty(target, 'stack', {{set(v) {{$262.gc(); if ('{phase}' === 'accessor-throw') throw marker; this.saved = v;}}}});
                    if ('{phase}' === 'empty-accessor') Object.defineProperty(target, 'stack', {{get:undefined, set:undefined}});
                    if ('{phase}' === 'getter-only') Object.defineProperty(target, 'stack', {{get() {{return 'old';}}}});
                    if ('{phase}' === 'nonextensible') Object.preventExtensions(target);
                    if ('{phase}'.startsWith('descriptor-') || '{phase}'.startsWith('define-') || '{phase}'.startsWith('set-'))
                        return new Proxy(target, {{
                            get getOwnPropertyDescriptor() {{$262.gc(); if ('{phase}' === 'descriptor-lookup-throw') throw marker;
                                return function(t,k) {{$262.gc(); if ('{phase}' === 'descriptor-call-throw') throw marker; return Reflect.getOwnPropertyDescriptor(t,k);}};
                            }},
                            get defineProperty() {{$262.gc(); if ('{phase}' === 'define-lookup-throw') throw marker;
                                return function(t,k,d) {{$262.gc(); if ('{phase}' === 'define-call-throw') throw marker;
                                    if ('{phase}' === 'define-false') return false; return Reflect.defineProperty(t,k,d);}};
                            }},
                            set(t,k,v) {{$262.gc(); if ('{phase}' === 'set-call-throw') throw marker;
                                if ('{phase}' === 'set-false') return false; return Reflect.set(t,k,v,t);
                            }}
                        }});
                    return target;
                }}
            "#
            );
            let program = compile(&source, "error-stack-root-lifecycle.js").unwrap();
            vm.execute(&program).unwrap();
            let atom = vm.intern_atom("factory");
            let factory = vm.own_property(vm.realm.globals, atom).unwrap();
            let target = vm
                .call_value(&program, factory, Value::UNDEFINED, &[])
                .unwrap();
            let hold = vm.heap.root(target);
            let value = if phase == "nonstring" {
                Value::number(1.0)
            } else {
                vm.heap
                    .alloc_string("fresh-stack".into())
            };
            let target = vm.heap.root_value(hold).unwrap();
            let target_weak = vm.heap.weak_handle(target);
            let value_weak = vm.heap.weak_handle(value);
            vm.heap.release_root(hold);
            let roots = vm.heap.root_count_for_test();
            let calls = vm.active_call_roots.len();
            let outcome = vm.error_stack_setter(&program, target, &[value]);
            // A borrowed V8 stack setter ignores receivers without captured
            // stack data, including proxies, primitives and arbitrary accessors.
            // It must not invoke their descriptor or setter hooks.
            assert!(outcome.is_ok(), "{phase}");
            assert_eq!(vm.heap.root_count_for_test(), roots, "{phase}");
            assert_eq!(vm.active_call_roots.len(), calls);
            vm.collect_now(&program);
            if let Some(weak) = target_weak {
                assert_eq!(
                    vm.heap.weak_value(weak).is_some(),
                    phase == "home",
                    "{phase}"
                );
            }
            if let Some(weak) = value_weak {
                assert!(vm.heap.weak_value(weak).is_none(), "{phase}");
            }
        }
    }
}
