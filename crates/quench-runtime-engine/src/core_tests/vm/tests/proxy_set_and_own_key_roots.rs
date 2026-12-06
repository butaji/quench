//! VM regressions: proxy set and own key roots.

use super::*;
use quench_runtime::ResidualProgram;
use quench_runtime::heap::WeakHandle;

#[test]
fn proxy_own_key_roots_release_after_invariant_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "accept",
            "lookup-throw",
            "trap-throw",
            "result-throw",
            "extensible-throw",
            "target-keys-throw",
            "descriptor-throw",
            "omit",
            "duplicate",
            "invalid-type",
            "extra",
            "revoked",
            "fallback",
        ] {
            let mut vm = Vm::new(TestHost::default().with_test262());
            let source = own_key_roots_source(phase);
            let program = compile(&source, "proxy-own-key-roots.js").unwrap();
            check_own_key_roots(&mut vm, &program, phase);
        }
    }
}

fn own_key_roots_source(phase: &str) -> String {
    format!(
        r#"
                var marker = {{kind:'{phase}'}};
                function makeProxy() {{
                    var target = {{first:42, later:43}};
                    Object.defineProperty(target,'first',{{configurable:false}});
                    Object.preventExtensions(target);
                    target = new Proxy(target, {{isExtensible(object) {{
                        $262.gc(); if ('{phase}' === 'extensible-throw') throw marker;
                        return Reflect.isExtensible(object);
                    }}, ownKeys(object) {{
                        $262.gc(); if ('{phase}' === 'target-keys-throw') throw marker;
                        return Reflect.ownKeys(object);
                    }}, getOwnPropertyDescriptor(object,key) {{
                        $262.gc(); if ('{phase}' === 'descriptor-throw' && key === 'later') throw marker;
                        return Reflect.getOwnPropertyDescriptor(object,key);
                    }}}});
                    var handler = {{get ownKeys() {{
                        $262.gc(); if ('{phase}' === 'lookup-throw') throw marker;
                        if ('{phase}' === 'fallback') return null;
                        return function() {{
                            $262.gc(); if ('{phase}' === 'trap-throw') throw marker;
                            if ('{phase}' === 'omit') return ['later'];
                            if ('{phase}' === 'duplicate') return ['first','first'];
                            if ('{phase}' === 'extra') return ['first','later','extra'];
                            if ('{phase}' === 'invalid-type') return [undefined];
                            return {{length:2, get 0() {{return 'first';}}, get 1() {{
                                $262.gc(); if ('{phase}' === 'result-throw') throw marker; return 'later';
                            }}}};
                        }};
                    }}}};
                    if ('{phase}' === 'revoked') {{var revoked=Proxy.revocable(target,handler);revoked.revoke();return revoked.proxy;}}
                    return new Proxy(target,handler);
                }}
            "#
    )
}

fn check_own_key_roots(vm: &mut Vm, program: &ResidualProgram, phase: &str) {
    vm.execute(program).unwrap();
    let make = vm.intern_atom("makeProxy");
    let make = vm.own_property(vm.core.realm.globals, make).unwrap();
    let proxy = vm.call_value(program, make, Value::UNDEFINED, &[]).unwrap();
    let weak = vm.core.heap.weak_handle(proxy).unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.proxy_own_keys(program, proxy);
    assert_own_keys_outcome(vm, program, phase, result);
    assert_eq!(vm.core.heap.root_count_for_test(), roots, "{phase}");
    assert_eq!(vm.call_stack.active_call_roots.len(), calls, "{phase}");
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(weak).is_none(), "{phase}");
}

fn assert_own_keys_outcome(
    vm: &mut Vm,
    program: &ResidualProgram,
    phase: &str,
    result: Result<Vec<Value>, JsError>,
) {
    match phase {
        "accept" | "fallback" => {
            let keys = result.unwrap();
            assert_eq!(
                keys.iter()
                    .map(|key| vm.to_string(program, *key).unwrap())
                    .collect::<Vec<_>>(),
                ["first", "later"]
            );
        }
        "omit" | "duplicate" | "extra" | "invalid-type" | "revoked" => assert!(
            vm.format_error(program, &result.unwrap_err())
                .contains("TypeError")
        ),
        _ => {
            let marker = vm.intern_atom("marker");
            assert_eq!(
                result.unwrap_err().thrown_value(),
                vm.own_property(vm.core.realm.globals, marker)
            );
        }
    }
}

#[test]
fn proxy_set_roots_release_after_collecting_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for symbol in [false, true] {
            for phase in [
                "accept",
                "reject",
                "lookup-throw",
                "trap-throw",
                "descriptor-throw",
                "frozen",
                "forward",
            ] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = set_roots_source(symbol, phase);
                let program = compile(&source, "proxy-set-roots.js").unwrap();
                check_set_roots(&mut vm, &program, symbol, phase);
            }
        }
    }
}

fn set_roots_source(symbol: bool, phase: &str) -> String {
    format!(
        r#"
                    var events = [], marker = {{kind:'{phase}'}};
                    function makeOperands() {{
                        var key = {symbol} ? Symbol('entry') : 'entry';
                        var target = {{tag:41}};
                        if ('{phase}' === 'frozen') Object.defineProperty(target, key, {{value:99}});
                        target = new Proxy(target, {{getOwnPropertyDescriptor(object, key) {{
                            $262.gc(); events.push('descriptor');
                            if ('{phase}' === 'descriptor-throw') throw marker;
                            return Reflect.getOwnPropertyDescriptor(object, key);
                        }}}});
                        var handler = {{get set() {{
                            $262.gc(); events.push('lookup');
                            if ('{phase}' === 'lookup-throw') throw marker;
                            if ('{phase}' === 'forward') return undefined;
                            return function(target, key, value, receiver) {{
                                $262.gc(); events.push('trap');
                                if (target.tag !== 41 || value.rank !== 42 || receiver.rank !== 43
                                    || typeof key !== ({symbol} ? 'symbol' : 'string')) throw 'lost operand';
                                if ('{phase}' === 'trap-throw') throw marker;
                                return '{phase}' !== 'reject';
                            }};
                        }}}};
                        return [target, handler, {{rank:43}}, key, {{rank:42}}];
                    }}
                "#
    )
}

fn check_set_roots(vm: &mut Vm, program: &ResidualProgram, symbol: bool, phase: &str) {
    use super::super::property_key::PropertyKey;
    vm.execute(program).unwrap();
    let [target, handler, receiver, key, value] = set_roots_operands(vm, program);
    let weak = vm.core.heap.weak_handle(value).unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let property = if symbol {
        PropertyKey::symbol(key)
    } else {
        PropertyKey::string(vm.intern_atom("entry"))
    };
    let result = vm.proxy_set(program, target, handler, receiver, property, value);
    assert_set_outcome(vm, program, phase, result);
    assert_eq!(
        vm.core.heap.root_count_for_test(),
        roots,
        "{phase}, symbol={symbol}"
    );
    assert_eq!(
        vm.call_stack.active_call_roots.len(),
        calls,
        "{phase}, symbol={symbol}"
    );
    let rank = vm.intern_atom("rank");
    assert_eq!(
        vm.own_property(value, rank),
        Some(Value::number(42.0)),
        "{phase}"
    );
    assert_set_events(vm, program, phase, symbol);
    vm.collect_now(program);
    assert!(
        vm.core.heap.weak_value(weak).is_none(),
        "{phase}, symbol={symbol}"
    );
}

fn set_roots_operands(vm: &mut Vm, program: &ResidualProgram) -> [Value; 5] {
    let make = vm.intern_atom("makeOperands");
    let make = vm.own_property(vm.core.realm.globals, make).unwrap();
    let operands = vm.call_value(program, make, Value::UNDEFINED, &[]).unwrap();
    vm.array_values(operands).unwrap().try_into().unwrap()
}

fn assert_set_outcome(
    vm: &mut Vm,
    program: &ResidualProgram,
    phase: &str,
    result: Result<bool, JsError>,
) {
    match phase {
        "accept" | "forward" => assert!(result.unwrap()),
        "reject" => assert!(!result.unwrap()),
        "frozen" => assert!(
            vm.format_error(program, &result.unwrap_err())
                .contains("TypeError")
        ),
        _ => {
            let marker = vm.intern_atom("marker");
            assert_eq!(
                result.unwrap_err().thrown_value(),
                vm.own_property(vm.core.realm.globals, marker)
            );
        }
    }
}

fn assert_set_events(vm: &mut Vm, program: &ResidualProgram, phase: &str, symbol: bool) {
    let events = vm.intern_atom("events");
    let events = vm.own_property(vm.core.realm.globals, events).unwrap();
    let observed = vm
        .array_values(events)
        .unwrap()
        .iter()
        .map(|value| vm.to_string(program, *value).unwrap())
        .collect::<Vec<_>>();
    let expected: &[&str] = match phase {
        "lookup-throw" | "forward" => &["lookup"],
        "reject" | "trap-throw" => &["lookup", "trap"],
        _ => &["lookup", "trap", "descriptor"],
    };
    assert_eq!(observed, expected, "{phase}, symbol={symbol}");
}

#[test]
fn proxy_own_keys_keeps_captured_target_after_revoking_getter() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for trapped in [false, true] {
            for phase in ["success", "getter", "target", "trap"] {
                if !trapped && phase == "trap" {
                    continue;
                }
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = own_keys_revocation_source(trapped, phase);
                let program = compile(&source, "proxy-own-keys-revocation-roots.js").unwrap();
                check_own_keys_revocation(&mut vm, &program, trapped, phase);
            }
        }
    }
}

fn own_keys_revocation_source(trapped: bool, phase: &str) -> String {
    format!(
        r#"
                    function operand() {{
                        var revoke;
                        var r=Proxy.revocable(new Proxy({{first:42,[Symbol('entry')]:43}},{{ownKeys(object) {{
                            $262.gc();if ('{phase}'==='target') throw {{kind:'target'}};return Reflect.ownKeys(object);
                        }}}}),{{get ownKeys() {{
                            revoke();$262.gc();if ('{phase}'==='getter') throw {{kind:'getter'}};
                            if (!{trapped}) return null;
                            return function(object) {{$262.gc();if ('{phase}'==='trap') throw {{kind:'trap'}};return Reflect.ownKeys(object);}};
                        }}}});
                        revoke=r.revoke;
                        return r.proxy;
                    }}
                "#
    )
}

fn captured_target_and_handler(vm: &Vm, proxy: Value) -> (Value, Value) {
    match vm.core.heap.get(proxy) {
        Some(super::super::Cell::Proxy {
            target, handler, ..
        }) => (*target, *handler),
        _ => panic!("proxy"),
    }
}

fn check_own_keys_revocation(vm: &mut Vm, program: &ResidualProgram, trapped: bool, phase: &str) {
    vm.execute(program).unwrap();
    let atom = vm.intern_atom("operand");
    let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let proxy = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let (target, handler) = captured_target_and_handler(vm, proxy);
    let handles = [proxy, target, handler].map(|value| vm.core.heap.weak_handle(value).unwrap());
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let label = format!("trapped={trapped} {phase}");
    let result = vm.proxy_own_keys(program, proxy);
    assert_eq!(result.is_ok(), phase == "success", "{label}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    let keys = match result {
        Ok(keys) => assert_captured_keys(
            vm,
            program,
            [proxy, target, handler],
            &handles,
            &label,
            keys,
        ),
        Err(error) => {
            let atom = vm.intern_atom("kind");
            let kind = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(program, kind).unwrap(), phase);
            Vec::new()
        }
    };
    vm.collect_now(program);
    for handle in handles.into_iter().chain(keys) {
        assert!(vm.core.heap.weak_value(handle).is_none(), "{label}");
    }
}

/// The keys of a revoked-getter `ownKeys` that succeeded: the proxy's captured target and
/// handler are the only operands it may have read. Returns the symbol key's weak handle.
fn assert_captured_keys(
    vm: &mut Vm,
    program: &ResidualProgram,
    [proxy, target, handler]: [Value; 3],
    handles: &[WeakHandle; 3],
    label: &str,
    keys: Vec<Value>,
) -> Vec<WeakHandle> {
    assert_eq!(keys.len(), 2);
    assert_eq!(vm.to_string(program, keys[0]).unwrap(), "first");
    assert!(
        matches!(vm.core.heap.symbol_data(keys[1]),Some(quench_runtime::heap::SymbolData { description: Some(name), .. }) if name.as_ref()=="entry")
    );
    for (handle, value) in handles.iter().zip([proxy, target, handler]) {
        assert_eq!(vm.core.heap.weak_value(*handle), Some(value), "{label}");
    }
    assert!(
        matches!(vm.core.heap.get(proxy),Some(super::super::Cell::Proxy {target,handler,..}) if target.is_null()&&handler.is_null())
    );
    // A key a program spells is its shared atom string (`Vm::atom_string`),
    // kept with the program; the symbol key is the proxy target's own.
    let first = vm.intern_atom("first");
    assert_eq!(keys[0], vm.atom_string(first));
    vec![vm.core.heap.weak_handle(keys[1]).unwrap()]
}
