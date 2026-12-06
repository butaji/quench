//! VM regressions: proxy presence and revocation.

use super::*;

#[test]
fn array_results_survive_collections_in_proxy_traps() {
    // splice, slice and concat build their result while proxy traps run guest code
    // that allocates enough to collect.
    let source = "var churn = () => { let keep; for (let i = 0; i < 20000; i++) keep = { i, s: 'x' + i }; return keep; };\n\
         var target = []; for (let i = 0; i < 64; i++) target.push({ v: i });\n\
         var proxy = new Proxy(target, { get(t, k, r) { churn(); return Reflect.get(t, k, r); } });\n\
         var spliced = Array.prototype.splice.call(proxy, 0, 32);\n\
         var sliced = Array.prototype.slice.call(proxy, 0, 16);\n\
         var joined = Array.prototype.concat.call([], proxy, proxy).length;\n\
         var result = [spliced.length, spliced[31].v, sliced[15].v, joined, target.length].join();";
    assert_eq!(global_text(source, "result"), "32,31,47,64,32");
}

#[test]
fn proxy_reads_never_take_a_plain_object_read_cache() {
    // A proxy's own object has the shape of `{}`; a read site that cached `{}` must still
    // ask the proxy's handler (postcss-wtb: `new obj.constructor()` built a plain Object).
    let source = "class Rule {}\n\
         var proxy = new Proxy(new Rule(), { get(t, k) { return k === 'answer' ? 42 : t[k]; } });\n\
         function read(o) { return o.constructor; }\n\
         function answer(o) { return o.answer; }\n\
         for (let i = 0; i < 3; i++) { read({}); answer({ answer: 1 }); }\n\
         var result = [read(proxy).name, answer(proxy)].join();";
    assert_eq!(global_text(source, "result"), "Rule,42");
}

#[test]
fn proxy_presence_and_delete_root_fresh_operands_and_restore_scopes() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for remove in [false, true] {
            for symbol in [false, true] {
                for phase in [
                    "success",
                    "skip-validation",
                    "getter",
                    "trap",
                    "descriptor",
                    "field",
                    "extensible",
                    "invalid-trap",
                    "fallback",
                    "nonconfig",
                    "nonext",
                    "revoked",
                    "coercion",
                ] {
                    if symbol && phase == "coercion" {
                        continue;
                    }
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let method = if remove { "deleteProperty" } else { "has" };
                    let source = format!(
                        r#"
                        function operands() {{
                            var raw={{entry:42}};
                            if ('{phase}'==='nonconfig') Object.defineProperty(raw,'entry',{{configurable:false}});
                            if ('{phase}'==='nonext') Object.preventExtensions(raw);
                            var target=new Proxy(raw,{{
                                getOwnPropertyDescriptor(object,key) {{$262.gc();
                                    if ('{phase}'==='descriptor') throw {{kind:'descriptor'}};
                                    if ('{phase}'==='field') return {{value:42,writable:true,enumerable:true,get configurable() {{$262.gc();throw {{kind:'field'}};}}}};
                                    return Reflect.getOwnPropertyDescriptor(object,key);
                                }},
                                isExtensible(object) {{$262.gc();if ('{phase}'==='extensible') throw {{kind:'extensible'}};return Reflect.isExtensible(object);}}
                            }});
                            var handler={{get {method}() {{$262.gc();
                                if ('{phase}'==='getter') throw {{kind:'getter'}};
                                if ('{phase}'==='invalid-trap') return 1;
                                if ('{phase}'==='fallback') return null;
                                return function(object,key) {{$262.gc();if ('{phase}'==='trap') throw {{kind:'trap'}};
                                    return '{phase}'==='skip-validation' ? !{remove} : {remove};
                                }};
                            }}}};
                            if ('{phase}'==='revoked') {{var r=Proxy.revocable(target,handler);r.revoke();return [r.proxy,raw];}}
                            return [new Proxy(target,handler),raw];
                        }}
                        function keyOperand() {{return {{toString() {{$262.gc();throw {{kind:'coercion'}};}}}};}}
                    "#
                    );
                    let program = compile(&source, "proxy-presence-delete-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let atom = vm.intern_atom("operands");
                    let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                    let values = vm
                        .call_value(&program, factory, Value::UNDEFINED, &[])
                        .unwrap();
                    let (proxy, raw) = vm
                        .heap
                        .array_elements(values)
                        .map(|elements| (elements[0], elements[1]))
                        .expect("operands");
                    let key = if symbol {
                        vm.heap
                            .alloc_symbol(quench_runtime::heap::SymbolData::public(Some(
                                "entry".into(),
                            )))
                    } else if phase == "coercion" {
                        let atom = vm.intern_atom("keyOperand");
                        let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                        vm.call_value(&program, factory, Value::UNDEFINED, &[])
                            .unwrap()
                    } else {
                        vm.heap.alloc_string("entry".into())
                    };
                    if symbol {
                        if phase == "nonext" {
                            vm.object_data_mut(raw).unwrap().set_extensible(true);
                        }
                        vm.define_property_or_throw(
                            &program,
                            raw,
                            key,
                            super::super::object_descriptors::PropertyDescriptorRecord {
                                configurable: Some(phase != "nonconfig"),
                                ..super::super::object_descriptors::PropertyDescriptorRecord::data(
                                    Value::number(42.0),
                                )
                            },
                        )
                        .unwrap();
                        if phase == "nonext" {
                            vm.object_data_mut(raw).unwrap().set_extensible(false);
                        }
                    }
                    let handles = [proxy, key].map(|value| vm.heap.weak_handle(value).unwrap());
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let result = vm.call_reflect_native(
                        &program,
                        if remove {
                            Native::ReflectDeleteProperty
                        } else {
                            Native::ReflectHas
                        },
                        &[proxy, key],
                    );
                    assert_eq!(
                        result.is_ok(),
                        matches!(phase, "success" | "skip-validation" | "fallback"),
                        "remove={remove} symbol={symbol} {phase}"
                    );
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    match result {
                        Ok(result) => {
                            assert_eq!(
                                result,
                                Vm::integrity_bool(if phase == "fallback" {
                                    true
                                } else if phase == "skip-validation" {
                                    !remove
                                } else {
                                    remove
                                })
                            );
                            assert_eq!(
                                vm.heap.weak_value(handles[0]),
                                Some(proxy),
                                "remove={remove} symbol={symbol} {phase}"
                            );
                            assert_eq!(vm.heap.weak_value(handles[1]), Some(key));
                            assert!(if symbol {
                                matches!(vm.heap.symbol_data(key),Some(quench_runtime::heap::SymbolData { description: Some(name), .. }) if name.as_ref()=="entry")
                            } else {
                                vm.heap
                                    .string(key)
                                    .is_some_and(|name| name.host_string() == "entry")
                            });
                        }
                        Err(error) => {
                            if matches!(phase, "invalid-trap" | "nonconfig" | "nonext" | "revoked")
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
                    for handle in handles {
                        assert!(
                            vm.heap.weak_value(handle).is_none(),
                            "remove={remove} symbol={symbol} {phase}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn proxy_revocation_consumes_captured_ownership_and_preserves_kind() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (kind, body, callable, constructable) in [
            ("object", "return {};", false, false),
            ("callable", "return ()=>42;", true, false),
            ("constructor", "return function(){return 42;};", true, true),
        ] {
            for owner in ["proxy", "revoker", "record"] {
                for entry in ["direct", "call", "guarded"] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let program = compile(
                        &format!("function operand() {{{body}}}"),
                        "proxy-revocation-owners.js",
                    )
                    .unwrap();
                    vm.execute(&program).unwrap();
                    let atom = vm.intern_atom("operand");
                    let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                    let target = vm
                        .call_value(&program, factory, Value::UNDEFINED, &[])
                        .unwrap();
                    let handler = vm.object();
                    let record = vm.proxy_revocable(&program, &[target, handler]).unwrap();
                    let atom = vm.intern_atom("proxy");
                    let proxy = vm.own_property(record, atom).unwrap();
                    let atom = vm.intern_atom("revoke");
                    let revoke = vm.own_property(record, atom).unwrap();
                    let handles = [target, handler, proxy, revoke, record]
                        .map(|value| vm.heap.weak_handle(value).unwrap());
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let active_native = vm.host_frame_count();
                    let realm = vm.realm.globals;
                    let revoke_root = vm.heap.root(revoke);
                    let owner_root = match owner {
                        "proxy" => Some(vm.heap.root(proxy)),
                        "record" => Some(vm.heap.root(record)),
                        _ => None,
                    };
                    if owner == "record" {
                        let key = vm.heap.alloc_string("proxy".into());
                        assert_eq!(
                            vm.object_delete_property(&program, &[record, key]).unwrap(),
                            Value::TRUE
                        );
                    }
                    vm.collect_now(&program);
                    for (handle, value) in handles[..4].iter().zip([target, handler, proxy, revoke])
                    {
                        assert_eq!(
                            vm.heap.weak_value(*handle),
                            Some(value),
                            "{kind} {owner} {entry}"
                        );
                    }
                    for _ in 0..2 {
                        let result = match entry {
                            "direct" => vm.proxy_revoke(revoke),
                            "call" => vm.call_value(&program, revoke, Value::TRUE, &[Value::FALSE]),
                            _ => vm.call_native_guarded(
                                &program,
                                Native::ProxyRevoke,
                                Value::TRUE,
                                &[Value::FALSE],
                                revoke,
                            ),
                        };
                        assert_eq!(result.unwrap(), Value::UNDEFINED);
                        assert_eq!(vm.active_call_roots.len(), calls);
                        assert_eq!(vm.host_frame_count(), active_native);
                        assert_eq!(vm.realm.globals, realm);
                    }
                    assert_eq!(vm.is_function(proxy), callable, "{kind} {owner} {entry}");
                    assert_eq!(
                        vm.is_constructable(proxy),
                        constructable,
                        "{kind} {owner} {entry}"
                    );
                    if owner != "revoker" {
                        vm.heap.release_root(revoke_root);
                    }
                    vm.collect_now(&program);
                    assert!(
                        vm.heap.weak_value(handles[0]).is_none(),
                        "target retained: {kind} {owner} {entry}"
                    );
                    assert!(
                        vm.heap.weak_value(handles[1]).is_none(),
                        "handler retained: {kind} {owner} {entry}"
                    );
                    assert_eq!(
                        vm.heap.weak_value(handles[2]),
                        (owner == "proxy").then_some(proxy),
                        "{kind} {owner} {entry}"
                    );
                    assert_eq!(
                        vm.heap.weak_value(handles[3]),
                        (owner != "proxy").then_some(revoke)
                    );
                    assert_eq!(
                        vm.heap.weak_value(handles[4]),
                        (owner == "record").then_some(record)
                    );
                    if owner != "proxy" {
                        assert!(
                            matches!(vm.heap.function(revoke),Some(quench_runtime::heap::FunctionRecord {env,..}) if env.is_null())
                        );
                        assert_eq!(
                            vm.call_value(&program, revoke, Value::UNDEFINED, &[])
                                .unwrap(),
                            Value::UNDEFINED
                        );
                    }
                    if let Some(root) = owner_root {
                        vm.heap.release_root(root);
                    } else {
                        vm.heap.release_root(revoke_root);
                    }
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    vm.collect_now(&program);
                    for handle in handles {
                        assert!(
                            vm.heap.weak_value(handle).is_none(),
                            "{kind} {owner} {entry}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn private_field_initialization_does_not_follow_proxy_prototypes() {
    let source = r#"
      const events=[];
      const prototype=new Proxy({}, {
        get(){events.push('get');throw Error('public get');},
        set(){events.push('set');throw Error('public set');},
        getOwnPropertyDescriptor(){events.push('descriptor');throw Error('public descriptor');},
        getPrototypeOf(){events.push('prototype');throw Error('public prototype');}
      });
      class ReturnValue { constructor(value){return value;} }
      class Stamp extends ReturnValue {
        #value;
        constructor(value){super(value);this.#value=42;}
        static read(value){return value.#value;}
        static has(value){return #value in value;}
      }
      const object=Object.create(prototype);
      const result=new Stamp(object);
      print(JSON.stringify([result===object,Stamp.has(object),Stamp.read(object),events]));
    "#;
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let program = compile(source, "private-proxy-prototype.js").unwrap();
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["[true,true,42,[]]"]);
    }
}
