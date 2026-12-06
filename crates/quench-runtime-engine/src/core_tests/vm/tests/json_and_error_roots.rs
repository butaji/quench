//! VM regressions: json and error roots.

use super::*;
use quench_runtime::ResidualProgram;
use quench_runtime::heap::WeakHandle;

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
            let source = json_revival_source(phase);
            let program = compile(&source, "json-revival-roots.js").unwrap();
            run_json_revival_case(&program, phase);
        }
    }
}

fn json_revival_source(phase: &str) -> String {
    format!(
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
    )
}

fn run_json_revival_case(program: &ResidualProgram, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let values = ["revive", "marker"].map(|name| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.core.realm.globals, atom).unwrap()
    });
    let text = vm
        .heap
        .alloc_string(r#"{"first":0,"target":{"entry":1}}"#.into());
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.json_parse(program, &[text, values[0]]);
    let weak = assert_revival_outcome(&mut vm, program, result, values[1], phase);
    assert_eq!(vm.core.heap.root_count_for_test(), roots, "{phase}");
    assert_eq!(vm.call_stack.active_call_roots.len(), calls, "{phase}");
    vm.collect_now(program);
    if let Some(weak) = weak {
        assert!(vm.core.heap.weak_value(weak).is_none());
    }
}

fn assert_revival_outcome(
    vm: &mut Vm,
    program: &ResidualProgram,
    result: Result<Value, JsError>,
    marker: Value,
    phase: &str,
) -> Option<WeakHandle> {
    match phase {
        "success" => {
            let result = result.unwrap();
            let target = vm.intern_atom("target");
            let target = vm.own_property(result, target).unwrap();
            let entry = vm.intern_atom("entry");
            let entry = vm.own_property(target, entry).unwrap();
            let rank = vm.intern_atom("rank");
            assert_eq!(vm.own_property(entry, rank), Some(Value::number(42.0)));
            Some(vm.core.heap.weak_handle(result).unwrap())
        }
        "is-array-throw" => {
            let error = result.unwrap_err();
            assert!(vm.format_error(program, &error).contains("TypeError"));
            None
        }
        _ => {
            assert_eq!(result.unwrap_err().thrown_value(), Some(marker), "{phase}");
            None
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
            let source = error_stack_source(phase);
            let program = compile(&source, "error-stack-root-lifecycle.js").unwrap();
            run_error_stack_setter_case(&program, phase);
        }
    }
}

fn error_stack_source(phase: &str) -> String {
    format!(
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
    )
}

/// Builds the setter receiver and value, then drops the temporary root that held the receiver.
fn stack_setter_operands(vm: &mut Vm, program: &ResidualProgram, phase: &str) -> (Value, Value) {
    let atom = vm.intern_atom("factory");
    let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let target = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let hold = vm.core.heap.root(target);
    let value = if phase == "nonstring" {
        Value::number(1.0)
    } else {
        vm.core.heap.alloc_string("fresh-stack".into())
    };
    let target = vm.core.heap.root_value(hold).unwrap();
    vm.core.heap.release_root(hold);
    (target, value)
}

fn run_error_stack_setter_case(program: &ResidualProgram, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let (target, value) = stack_setter_operands(&mut vm, program, phase);
    let target_weak = vm.core.heap.weak_handle(target);
    let value_weak = vm.core.heap.weak_handle(value);
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let outcome = vm.error_stack_setter(program, target, &[value]);
    // A borrowed V8 stack setter ignores receivers without captured
    // stack data, including proxies, primitives and arbitrary accessors.
    // It must not invoke their descriptor or setter hooks.
    assert!(outcome.is_ok(), "{phase}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots, "{phase}");
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    vm.collect_now(program);
    if let Some(weak) = target_weak {
        assert_eq!(
            vm.core.heap.weak_value(weak).is_some(),
            phase == "home",
            "{phase}"
        );
    }
    if let Some(weak) = value_weak {
        assert!(vm.core.heap.weak_value(weak).is_none(), "{phase}");
    }
}
