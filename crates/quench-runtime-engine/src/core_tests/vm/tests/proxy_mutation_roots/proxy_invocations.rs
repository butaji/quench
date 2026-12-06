//! VM regressions: proxy invocations (apply and construct) root their operands and results.

use super::*;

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
    let handles = [proxy, receiver, arg].map(|value| vm.core.heap.weak_handle(value).unwrap());
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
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
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    let result_handle = invocation_outcome(
        &mut vm,
        program,
        (construct, phase),
        [proxy, receiver, arg],
        handles,
        result,
    );
    assert_invocation_released(&mut vm, program, (construct, phase), handles, result_handle);
}

fn assert_invocation_released(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    (construct, phase): (bool, &str),
    handles: [quench_runtime::heap::WeakHandle; 3],
    result_handle: Option<quench_runtime::heap::WeakHandle>,
) {
    vm.collect_now(program);
    for handle in handles {
        assert!(
            vm.core.heap.weak_value(handle).is_none(),
            "construct={construct} {phase}"
        );
    }
    if let Some(handle) = result_handle {
        assert!(vm.core.heap.weak_value(handle).is_none());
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
        vm.core.heap.weak_value(handles[0]),
        Some(proxy),
        "construct={construct} {phase}"
    );
    assert_eq!(vm.core.heap.weak_value(handles[2]), Some(arg));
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
    vm.core.heap.weak_handle(result).unwrap()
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
