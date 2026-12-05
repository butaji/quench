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
                    let source = receiver_proxy_source(symbol, existing, phase);
                    let program = compile(&source, "symbol-receiver-roots.js").unwrap();
                    check_receiver_proxy_write(&program, symbol, existing, phase);
                }
            }
        }
    }
}

fn receiver_proxy_source(symbol: bool, existing: bool, phase: &str) -> String {
    format!(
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
    )
}

fn check_receiver_proxy_write(
    program: &quench_runtime::ResidualProgram,
    symbol: bool,
    existing: bool,
    phase: &str,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let operands = receiver_operands(&mut vm, program);
    let value = operands[2];
    let weak = vm.heap.weak_handle(value).unwrap();
    let roots = vm.heap.root_count_for_test();
    let calls = vm.active_call_roots.len();
    let result = receiver_write(&mut vm, program, symbol, operands);
    assert_receiver_write_outcome(&mut vm, phase, result);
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
    vm.collect_now(program);
    assert!(
        vm.heap.weak_value(weak).is_none(),
        "{phase}, existing={existing}"
    );
}

fn receiver_operands(vm: &mut Vm, program: &quench_runtime::ResidualProgram) -> [Value; 4] {
    let operands = call_global_function(vm, program, "makeOperands");
    vm.array_values(operands).unwrap().try_into().unwrap()
}

fn receiver_write(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    symbol: bool,
    [target, key, value, receiver]: [Value; 4],
) -> Result<bool, quench_runtime::vm::JsError> {
    if symbol {
        vm.set_symbol_property_with_receiver(program, target, key, value, receiver)
    } else {
        let atom = vm.intern_atom("entry");
        vm.set_property_with_receiver(program, target, atom, value, receiver)
    }
}

fn assert_receiver_write_outcome(
    vm: &mut Vm,
    phase: &str,
    result: Result<bool, quench_runtime::vm::JsError>,
) {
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
}

fn call_global_function(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    name: &str,
) -> Value {
    let atom = vm.intern_atom(name);
    let function = vm.own_property(vm.realm.globals, atom).unwrap();
    vm.call_value(program, function, Value::UNDEFINED, &[])
        .unwrap()
}

fn ranked_object(vm: &mut Vm, program: &quench_runtime::ResidualProgram, rank: f64) -> Value {
    let object = vm.object();
    vm.set_named(program, object, "rank", Value::number(rank))
        .unwrap();
    object
}

fn succeeds_on_trap_or_fallback(phase: &str) -> bool {
    phase == "success" || phase == "fallback"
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
                    let source = proxy_mutation_source(prototype, phase);
                    let program = compile(&source, "proxy-mutation-roots.js").unwrap();
                    check_proxy_mutation_roots(&program, reflect, prototype, phase);
                }
            }
        }
    }
}

fn proxy_mutation_source(prototype: bool, phase: &str) -> String {
    format!(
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
    )
}

fn check_proxy_mutation_roots(
    program: &quench_runtime::ResidualProgram,
    reflect: bool,
    prototype: bool,
    phase: &str,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let target = call_global_function(&mut vm, program, "operand");
    let target_handle = vm.heap.weak_handle(target).unwrap();
    let proto = mutation_prototype(&mut vm, program, prototype);
    let proto_handle = vm.heap.weak_handle(proto);
    let roots = vm.heap.root_count_for_test();
    let calls = vm.active_call_roots.len();
    let result = run_proxy_mutation(&mut vm, program, (reflect, prototype), [target, proto]);
    assert_eq!(
        result.is_ok(),
        succeeds_on_trap_or_fallback(phase) || (reflect && phase == "reject"),
        "reflect={reflect} prototype={prototype} {phase}"
    );
    assert_eq!(vm.heap.root_count_for_test(), roots);
    assert_eq!(vm.active_call_roots.len(), calls);
    match result {
        Ok(result) => assert_proxy_mutation_result(
            &mut vm,
            (reflect, prototype, phase),
            [target, proto],
            (target_handle, proto_handle),
            result,
        ),
        Err(error) => assert_proxy_mutation_error(&mut vm, program, phase, &error),
    }
    vm.collect_now(program);
    assert!(vm.heap.weak_value(target_handle).is_none());
    if let Some(proto_handle) = proto_handle {
        assert!(
            vm.heap.weak_value(proto_handle).is_none(),
            "reflect={reflect} prototype={prototype} {phase}"
        );
    }
}

fn mutation_prototype(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    prototype: bool,
) -> Value {
    if prototype {
        ranked_object(vm, program, 42.0)
    } else {
        Value::NULL
    }
}

fn run_proxy_mutation(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    (reflect, prototype): (bool, bool),
    [target, proto]: [Value; 2],
) -> Result<Value, quench_runtime::vm::JsError> {
    let native = proxy_mutation_native(reflect, prototype);
    let args = if prototype {
        vec![target, proto]
    } else {
        vec![target]
    };
    if reflect {
        vm.call_reflect_native(program, native, &args)
    } else {
        vm.call_object_native(program, native, &args)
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

fn assert_proxy_mutation_result(
    vm: &mut Vm,
    (reflect, prototype, phase): (bool, bool, &str),
    [target, proto]: [Value; 2],
    (target_handle, proto_handle): (
        quench_runtime::heap::WeakHandle,
        Option<quench_runtime::heap::WeakHandle>,
    ),
    result: Value,
) {
    let success = succeeds_on_trap_or_fallback(phase);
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

fn assert_proxy_mutation_error(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    phase: &str,
    error: &quench_runtime::vm::JsError,
) {
    if matches!(phase, "reject" | "invalid-trap" | "invariant" | "revoked") {
        assert!(vm.format_error(program, error).contains("TypeError"));
    } else {
        let atom = vm.intern_atom("kind");
        let kind = vm
            .own_property(error.thrown_value().unwrap(), atom)
            .unwrap();
        assert_eq!(vm.to_string(program, kind).unwrap(), phase);
    }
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
                let source = proxy_invocation_source(construct, phase);
                let program = compile(&source, "proxy-invocation-roots.js").unwrap();
                check_proxy_invocation_roots(&program, construct, phase);
            }
        }
    }
}

fn proxy_invocation_source(construct: bool, phase: &str) -> String {
    let method = if construct { "construct" } else { "apply" };
    format!(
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
    )
}

fn check_proxy_invocation_roots(
    program: &quench_runtime::ResidualProgram,
    construct: bool,
    phase: &str,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let proxy = call_global_function(&mut vm, program, "operand");
    let receiver = ranked_object(&mut vm, program, 46.0);
    let arg = ranked_object(&mut vm, program, 47.0);
    let handles = [proxy, receiver, arg].map(|value| vm.heap.weak_handle(value).unwrap());
    let roots = vm.heap.root_count_for_test();
    let calls = vm.active_call_roots.len();
    let result = if construct {
        vm.proxy_construct(program, proxy, proxy, &[arg])
    } else {
        vm.proxy_call(program, proxy, receiver, &[arg])
    };
    assert_eq!(
        result.is_ok(),
        succeeds_on_trap_or_fallback(phase),
        "construct={construct} {phase}"
    );
    assert_eq!(vm.heap.root_count_for_test(), roots);
    assert_eq!(vm.active_call_roots.len(), calls);
    let operands = [proxy, receiver, arg];
    let result_handle = invocation_outcome(
        &mut vm,
        program,
        (construct, phase),
        operands,
        handles,
        result,
    );
    vm.collect_now(program);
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

fn invocation_outcome(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    (construct, phase): (bool, &str),
    operands: [Value; 3],
    handles: [quench_runtime::heap::WeakHandle; 3],
    result: Result<Value, quench_runtime::vm::JsError>,
) -> Option<quench_runtime::heap::WeakHandle> {
    match result {
        Ok(result) => Some(assert_invocation_result(
            vm,
            (construct, phase),
            operands,
            handles,
            result,
        )),
        Err(error) => {
            assert_invocation_error(vm, program, (construct, phase), &error);
            None
        }
    }
}

fn assert_invocation_result(
    vm: &mut Vm,
    (construct, phase): (bool, &str),
    [proxy, receiver, arg]: [Value; 3],
    handles: [quench_runtime::heap::WeakHandle; 3],
    result: Value,
) -> quench_runtime::heap::WeakHandle {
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
            assert_eq!(vm.own_property(receiver, rank), Some(Value::number(46.0)));
        }
    }
    vm.heap.weak_handle(result).unwrap()
}

fn assert_invocation_error(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    (construct, phase): (bool, &str),
    error: &quench_runtime::vm::JsError,
) {
    if matches!(phase, "getter" | "trap") {
        let atom = vm.intern_atom("kind");
        let kind = vm
            .own_property(error.thrown_value().unwrap(), atom)
            .unwrap();
        assert_eq!(vm.to_string(program, kind).unwrap(), phase);
    } else {
        assert!(
            vm.format_error(program, error).contains("TypeError"),
            "construct={construct} {phase}: {}",
            vm.format_error(program, error)
        );
    }
}
