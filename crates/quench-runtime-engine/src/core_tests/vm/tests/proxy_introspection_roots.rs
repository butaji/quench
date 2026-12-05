//! VM regressions: proxy introspection roots.

use super::super::property_key::PropertyKey;
use super::*;
use quench_runtime::heap::WeakHandle;

#[test]
fn proxy_introspection_roots_release_after_nested_validation() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for operation in ["prototype", "descriptor", "extensible"] {
            let phases: &[&str] = match operation {
                "prototype" => &[
                    "success",
                    "getter",
                    "trap",
                    "extensible",
                    "target-prototype",
                    "fallback",
                    "revoke-fallback",
                    "invalid-trap",
                    "invalid-result",
                    "mismatch",
                    "revoked",
                    "sealed",
                ],
                "descriptor" => &[
                    "success",
                    "key",
                    "getter",
                    "trap",
                    "target-descriptor",
                    "extensible",
                    "descriptor-value",
                    "fallback",
                    "revoke-fallback",
                    "invalid-trap",
                    "invalid-result",
                    "mismatch",
                    "revoked",
                    "hide-absent",
                    "hide-present",
                    "hide-frozen",
                ],
                _ => &[
                    "success",
                    "getter",
                    "trap",
                    "extensible",
                    "fallback",
                    "revoke-fallback",
                    "invalid-trap",
                    "mismatch",
                    "revoked",
                ],
            };
            for phase in phases {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = format!(
                    r#"
                    function operands() {{
                        var raw=Object.create({{rank:46}});raw.entry={{rank:42}};
                        if ('{phase}'==='hide-frozen') Object.defineProperty(raw,'entry',{{configurable:false}});
                        if ('{operation}'==='prototype' && ('{phase}'==='target-prototype' || '{phase}'==='mismatch' || '{phase}'==='sealed')) Object.preventExtensions(raw);
                        var target=new Proxy(raw,{{
                            getOwnPropertyDescriptor(object,key) {{$262.gc();if ('{phase}'==='target-descriptor') throw {{kind:'target-descriptor'}};return Reflect.getOwnPropertyDescriptor(object,key);}},
                            get isExtensible() {{$262.gc();return function(object) {{$262.gc();if ('{phase}'==='extensible') throw {{kind:'extensible'}};return Reflect.isExtensible(object);}};}},
                            getPrototypeOf(object) {{$262.gc();if ('{phase}'==='target-prototype') throw {{kind:'target-prototype'}};return Reflect.getPrototypeOf(object);}}
                        }});
                        function method() {{$262.gc();if ('{phase}'==='getter') throw {{kind:'getter'}};
                            if ('{phase}'==='invalid-trap') return 1;
                            if ('{phase}'==='revoke-fallback') {{revocable.revoke();$262.gc();return null;}}
                            if ('{phase}'==='fallback') return undefined;
                            return function() {{$262.gc();if ('{phase}'==='trap') throw {{kind:'trap'}};
                                if ('{phase}'==='invalid-result') return 1;
                                if ('{operation}'==='extensible') return '{phase}'!=='mismatch';
                                if ('{operation}'==='prototype') return '{phase}'==='sealed' ? Reflect.getPrototypeOf(target) : {{rank:44}};
                                if ('{phase}'.startsWith('hide-')) return undefined;
                                return {{get value() {{$262.gc();if ('{phase}'==='descriptor-value') throw {{kind:'descriptor-value'}};return {{rank:43}};}},
                                    writable:true,enumerable:true,configurable:'{phase}'!=='mismatch'}};
                            }};
                        }}
                        var revocable=Proxy.revocable(target,{{get getPrototypeOf() {{return method();}},get getOwnPropertyDescriptor() {{return method();}},get isExtensible() {{return method();}}}});
                        if ('{phase}'==='revoked') revocable.revoke();
                        return [revocable.proxy,{{toString() {{$262.gc();if ('{phase}'==='key') throw {{kind:'key'}};return '{phase}'==='hide-absent' ? 'missing' : 'entry';}}}}];
                    }}
                "#
                );
                let program = compile(&source, "proxy-introspection-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let atom = vm.intern_atom("operands");
                let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                let operands = vm
                    .call_value(&program, factory, Value::UNDEFINED, &[])
                    .unwrap();
                let args = vm
                    .heap
                    .array_elements(operands)
                    .map(|elements| elements.to_vec())
                    .expect("operands");
                let handles = args
                    .iter()
                    .map(|value| vm.heap.weak_handle(*value).unwrap())
                    .collect::<Vec<_>>();
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let result = match operation {
                    "prototype" => vm.object_get_prototype_of(&program, args[0]),
                    "descriptor" => vm.object_get_own_property_descriptor(&program, &args),
                    _ => vm.object_is_extensible(&program, &args[..1]),
                };
                let succeeds = matches!(
                    *phase,
                    "success"
                        | "fallback"
                        | "revoke-fallback"
                        | "sealed"
                        | "hide-absent"
                        | "hide-present"
                );
                assert_eq!(result.is_ok(), succeeds, "{operation} {phase}");
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                let result_handle = match result {
                    Ok(result) if operation == "extensible" => {
                        assert_eq!(result, Value::TRUE);
                        None
                    }
                    Ok(result) if phase.starts_with("hide-") => {
                        assert!(result.is_undefined());
                        None
                    }
                    Ok(result) => {
                        let rank_atom = vm.intern_atom("rank");
                        let value_atom = vm.intern_atom("value");
                        let value = if operation == "descriptor" {
                            vm.own_property(result, value_atom).unwrap()
                        } else {
                            result
                        };
                        let expected = if operation == "descriptor" {
                            if phase.ends_with("fallback") {
                                42.0
                            } else {
                                43.0
                            }
                        } else if phase.ends_with("fallback") || *phase == "sealed" {
                            46.0
                        } else {
                            44.0
                        };
                        assert_eq!(
                            vm.own_property(value, rank_atom),
                            Some(Value::number(expected))
                        );
                        Some(vm.heap.weak_handle(result).unwrap())
                    }
                    Err(error) => {
                        if matches!(
                            *phase,
                            "invalid-trap"
                                | "invalid-result"
                                | "mismatch"
                                | "revoked"
                                | "hide-frozen"
                        ) {
                            assert!(vm.format_error(&program, &error).contains("TypeError"));
                        } else {
                            let atom = vm.intern_atom("kind");
                            let value = vm
                                .own_property(error.thrown_value().unwrap(), atom)
                                .unwrap();
                            assert_eq!(vm.to_string(&program, value).unwrap(), *phase);
                        }
                        None
                    }
                };
                vm.collect_now(&program);
                for handle in handles {
                    assert!(vm.heap.weak_value(handle).is_none(), "{operation} {phase}");
                }
                if let Some(handle) = result_handle {
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}

#[test]
fn proxy_reads_root_operands_and_results_through_nested_callbacks() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for symbol in [false, true] {
            for phase in [
                "success",
                "getter",
                "trap",
                "descriptor",
                "field",
                "fallback",
                "invalid-trap",
                "revoked",
                "frozen-same",
                "frozen-different",
                "no-getter-undefined",
                "no-getter-value",
                "result-symbol",
            ] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = proxy_read_source(phase);
                let program = compile(&source, "proxy-read-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let (args, handles, property, key, key_handle) =
                    proxy_read_setup(&mut vm, &program, symbol);
                proxy_read_define(&mut vm, &program, phase, args[0], key);
                let result_handle =
                    proxy_read_check(&mut vm, &program, phase, symbol, &args, key, property);
                proxy_read_finish(
                    &mut vm,
                    &program,
                    symbol,
                    phase,
                    handles,
                    key,
                    key_handle,
                    result_handle,
                );
            }
        }
    }
}

fn proxy_read_source(phase: &str) -> String {
    format!(
        r#"
                    function operands() {{
                        var target=new Proxy({{}},{{getOwnPropertyDescriptor(object,key) {{$262.gc();
                            if ('{phase}'==='descriptor') throw {{kind:'descriptor'}};
                            if ('{phase}'==='field') return {{get value() {{$262.gc();throw {{kind:'field'}};}},writable:true,enumerable:true,configurable:true}};
                            return Reflect.getOwnPropertyDescriptor(object,key);
                        }}}});
                        var handler={{get get() {{$262.gc();if ('{phase}'==='getter') throw {{kind:'getter'}};
                            if ('{phase}'==='invalid-trap') return 1;
                            if ('{phase}'==='fallback') return null;
                            return function(object,key,receiver) {{$262.gc();if ('{phase}'==='trap') throw {{kind:'trap'}};
                                if ('{phase}'==='result-symbol') return Symbol('answer');
                                if ('{phase}'==='frozen-same') return 42;
                                if ('{phase}'==='frozen-different') return 43;
                                if ('{phase}'==='no-getter-undefined') return undefined;
                                if ('{phase}'==='no-getter-value') return 42;
                                return {{rank:47,key:key,receiver:receiver}};
                            }};
                        }}}};
                        return [target,handler,{{rank:46}}];
                    }}
                "#
    )
}

fn proxy_read_setup(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    symbol: bool,
) -> (Vec<Value>, Vec<WeakHandle>, PropertyKey, Value, WeakHandle) {
    let atom = vm.intern_atom("operands");
    let factory = vm.own_property(vm.realm.globals, atom).unwrap();
    let operands = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let args = vm
        .heap
        .array_elements(operands)
        .map(|elements| elements.to_vec())
        .expect("operands");
    let handles = args
        .iter()
        .map(|value| vm.heap.weak_handle(*value).unwrap())
        .collect::<Vec<_>>();
    let atom = vm.intern_atom("entry");
    let property = if symbol {
        super::super::property_key::PropertyKey::symbol(
            vm.heap
                .alloc_symbol(quench_runtime::heap::SymbolData::public(Some("entry".into()))),
        )
    } else {
        super::super::property_key::PropertyKey::string(atom)
    };
    let key = if symbol {
        property.symbol_value().unwrap()
    } else {
        vm.heap.alloc_string("entry".into())
    };
    let key_handle = vm.heap.weak_handle(key).unwrap();
    (args, handles, property, key, key_handle)
}

fn proxy_read_define(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    phase: &str,
    target: Value,
    key: Value,
) {
    if phase.starts_with("frozen-") || phase.starts_with("no-getter-") || phase == "fallback" {
        let record = if phase.starts_with("no-getter-") {
            super::super::object_descriptors::PropertyDescriptorRecord {
                value: None,
                writable: None,
                getter: Some(Value::UNDEFINED),
                setter: Some(Value::UNDEFINED),
                enumerable: Some(true),
                configurable: Some(false),
            }
        } else {
            super::super::object_descriptors::PropertyDescriptorRecord {
                writable: Some(false),
                configurable: Some(false),
                ..super::super::object_descriptors::PropertyDescriptorRecord::data(Value::number(
                    42.0,
                ))
            }
        };
        vm.define_property_or_throw(program, target, key, record)
            .unwrap();
    }
}

fn proxy_read_check(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    phase: &str,
    symbol: bool,
    args: &[Value],
    key: Value,
    property: PropertyKey,
) -> Option<quench_runtime::heap::WeakHandle> {
    let roots = vm.heap.root_count_for_test();
    let calls = vm.active_call_roots.len();
    let handler = if phase == "revoked" {
        Value::NULL
    } else {
        args[1]
    };
    let result = vm.proxy_get(program, args[0], handler, args[2], property);
    assert_eq!(
        result.is_ok(),
        matches!(
            phase,
            "success" | "fallback" | "frozen-same" | "no-getter-undefined" | "result-symbol"
        ),
        "symbol={symbol} {phase}"
    );
    assert_eq!(vm.heap.root_count_for_test(), roots);
    assert_eq!(vm.active_call_roots.len(), calls);
    proxy_read_outcome(vm, program, phase, symbol, args[2], key, result)
}

fn proxy_read_outcome(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    phase: &str,
    symbol: bool,
    args2: Value,
    key: Value,
    result: Result<Value, quench_runtime::vm::JsError>,
) -> Option<quench_runtime::heap::WeakHandle> {
    match result {
        Ok(result) if phase == "success" => {
            proxy_read_success(vm, program, symbol, args2, key, result)
        }
        Ok(result) if phase == "result-symbol" => {
            assert!(
                matches!(vm.heap.symbol_data(result),Some(quench_runtime::heap::SymbolData { description: Some(name), .. }) if name.as_ref()=="answer")
            );
            Some(vm.heap.weak_handle(result).unwrap())
        }
        Ok(result) => {
            assert_eq!(
                result,
                if phase == "no-getter-undefined" {
                    Value::UNDEFINED
                } else {
                    Value::number(42.0)
                }
            );
            None
        }
        Err(error) => proxy_read_error(vm, program, phase, &error),
    }
}

fn proxy_read_success(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    symbol: bool,
    args2: Value,
    key: Value,
    result: Value,
) -> Option<quench_runtime::heap::WeakHandle> {
    let rank = vm.intern_atom("rank");
    let receiver = vm.intern_atom("receiver");
    let key_atom = vm.intern_atom("key");
    assert_eq!(vm.own_property(result, rank), Some(Value::number(47.0)));
    assert_eq!(vm.own_property(result, receiver), Some(args2));
    assert_eq!(vm.own_property(args2, rank), Some(Value::number(46.0)));
    let returned_key = vm.own_property(result, key_atom).unwrap();
    if symbol {
        assert_eq!(returned_key, key);
        assert!(
            matches!(vm.heap.symbol_data(returned_key), Some(quench_runtime::heap::SymbolData { description: Some(name), .. }) if name.as_ref() == "entry")
        );
    } else {
        assert_eq!(vm.to_string(program, returned_key).unwrap(), "entry");
    }
    Some(vm.heap.weak_handle(result).unwrap())
}

fn proxy_read_error(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    phase: &str,
    error: &quench_runtime::vm::JsError,
) -> Option<quench_runtime::heap::WeakHandle> {
    if matches!(
        phase,
        "invalid-trap" | "revoked" | "frozen-different" | "no-getter-value"
    ) {
        assert!(vm.format_error(program, &error).contains("TypeError"));
    } else {
        let atom = vm.intern_atom("kind");
        let kind = vm
            .own_property(error.thrown_value().unwrap(), atom)
            .unwrap();
        assert_eq!(vm.to_string(program, kind).unwrap(), phase);
    }
    None
}

fn proxy_read_finish(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    symbol: bool,
    phase: &str,
    handles: Vec<quench_runtime::heap::WeakHandle>,
    key: Value,
    key_handle: quench_runtime::heap::WeakHandle,
    result_handle: Option<quench_runtime::heap::WeakHandle>,
) {
    vm.collect_now(program);
    for handle in handles {
        assert!(
            vm.heap.weak_value(handle).is_none(),
            "symbol={symbol} {phase}"
        );
    }
    // A raw handle names a record id, which a string allocated after the collection may
    // reuse: the key is gone when its record no longer holds it.
    assert!(
        vm.heap.weak_value(key_handle).is_none()
            || vm
                .heap
                .string(key)
                .is_some_and(|text| text.host_string() != "entry"),
        "symbol={symbol} {phase}"
    );
    if let Some(handle) = result_handle {
        assert!(vm.heap.weak_value(handle).is_none());
    }
}
