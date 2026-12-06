//! VM regressions: proxy reads of root operands and results through nested callbacks.

use super::super::super::object_descriptors::PropertyDescriptorRecord;
use super::super::super::property_key::PropertyKey;
use super::*;
use quench_runtime::heap::WeakHandle;

const PROXY_READ_PHASES: [&str; 13] = [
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
];

#[test]
fn proxy_reads_root_operands_and_results_through_nested_callbacks() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for symbol in [false, true] {
            for phase in PROXY_READ_PHASES {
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
    let args = call_operands(vm, program);
    let handles = args
        .iter()
        .map(|value| vm.core.heap.weak_handle(*value).unwrap())
        .collect::<Vec<_>>();
    let atom = vm.intern_atom("entry");
    let property =
        if symbol {
            PropertyKey::symbol(vm.core.heap.alloc_symbol(
                quench_runtime::heap::SymbolData::public(Some("entry".into())),
            ))
        } else {
            PropertyKey::string(atom)
        };
    let key = if symbol {
        property.symbol_value().unwrap()
    } else {
        vm.core.heap.alloc_string("entry".into())
    };
    let key_handle = vm.core.heap.weak_handle(key).unwrap();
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
            PropertyDescriptorRecord {
                value: None,
                writable: None,
                getter: Some(Value::UNDEFINED),
                setter: Some(Value::UNDEFINED),
                enumerable: Some(true),
                configurable: Some(false),
            }
        } else {
            PropertyDescriptorRecord {
                writable: Some(false),
                configurable: Some(false),
                ..PropertyDescriptorRecord::data(Value::number(42.0))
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
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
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
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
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
                matches!(vm.core.heap.symbol_data(result),Some(quench_runtime::heap::SymbolData { description: Some(name), .. }) if name.as_ref()=="answer")
            );
            Some(vm.core.heap.weak_handle(result).unwrap())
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
            matches!(vm.core.heap.symbol_data(returned_key), Some(quench_runtime::heap::SymbolData { description: Some(name), .. }) if name.as_ref() == "entry")
        );
    } else {
        assert_eq!(vm.to_string(program, returned_key).unwrap(), "entry");
    }
    Some(vm.core.heap.weak_handle(result).unwrap())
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
            vm.core.heap.weak_value(handle).is_none(),
            "symbol={symbol} {phase}"
        );
    }
    // A raw handle names a record id, which a string allocated after the collection may
    // reuse: the key is gone when its record no longer holds it.
    assert!(
        vm.core.heap.weak_value(key_handle).is_none()
            || vm
                .heap
                .string(key)
                .is_some_and(|text| text.host_string() != "entry"),
        "symbol={symbol} {phase}"
    );
    if let Some(handle) = result_handle {
        assert!(vm.core.heap.weak_value(handle).is_none());
    }
}
