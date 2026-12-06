//! VM regressions: enumeration roots.

use super::super::object_keys::EnumerableOwnPropertyKind;
use super::*;
use quench_runtime::heap::WeakHandle;
use quench_runtime::{Diagnostic, ResidualProgram};

type CompileFn = fn(&str, &str) -> Result<ResidualProgram, Vec<Diagnostic>>;

fn array_like_list_source(phase: &str, property_keys: bool) -> String {
    format!(
        r#"
                    var marker = {{kind:'{phase}'}}, reads = 0;
                    function makeList() {{return {{get length() {{
                        $262.gc(); if ('{phase}' === 'length-throw') throw marker;
                        return {{valueOf() {{
                            $262.gc(); if ('{phase}' === 'coercion-throw') throw marker;
                            return '{phase}' === 'reserve' ? Infinity : 2;
                        }}}};
                    }}, get 0() {{
                        $262.gc(); reads++;
                        if ('{phase}' === 'invalid') return undefined;
                        return {property_keys} ? Symbol('first') : {{rank:42}};
                    }}, get 1() {{
                        $262.gc(); reads++;
                        if ('{phase}' === 'element-throw') throw marker;
                        return {property_keys} ? 'later' : {{rank:43}};
                    }}}};}}
                "#
    )
}

fn assert_array_like_elements(
    vm: &mut Vm,
    program: &ResidualProgram,
    phase: &str,
    property_keys: bool,
    values: Vec<Value>,
) {
    assert_eq!(values.len(), 2);
    if phase == "invalid" {
        assert!(values[0].is_undefined());
    } else if property_keys {
        assert!(vm.core.heap.is_symbol(values[0]));
    } else {
        let rank = vm.intern_atom("rank");
        assert_eq!(vm.own_property(values[0], rank), Some(Value::number(42.0)));
    }
    if property_keys {
        assert_eq!(vm.to_string(program, values[1]).unwrap(), "later");
    } else {
        let rank = vm.intern_atom("rank");
        assert_eq!(vm.own_property(values[1], rank), Some(Value::number(43.0)));
    }
}

fn assert_array_like_outcome(
    vm: &mut Vm,
    program: &ResidualProgram,
    phase: &str,
    property_keys: bool,
    result: Result<Vec<Value>, JsError>,
) {
    if phase == "accept" || (phase == "invalid" && !property_keys) {
        assert_array_like_elements(vm, program, phase, property_keys, result.unwrap());
    } else if phase == "reserve" || phase == "invalid" {
        assert!(
            vm.format_error(program, &result.unwrap_err())
                .contains("TypeError")
        );
    } else {
        let marker = vm.intern_atom("marker");
        assert_eq!(
            result.unwrap_err().thrown_value(),
            vm.own_property(vm.core.realm.globals, marker)
        );
    }
}

fn assert_array_like_reads(vm: &mut Vm, phase: &str, property_keys: bool) {
    let reads = vm.intern_atom("reads");
    let expected = if phase == "invalid" && property_keys {
        1.0
    } else if matches!(phase, "accept" | "invalid" | "element-throw") {
        2.0
    } else {
        0.0
    };
    assert_eq!(
        vm.own_property(vm.core.realm.globals, reads),
        Some(Value::number(expected))
    );
}

fn check_array_like_list_phase(compile: CompileFn, property_keys: bool, phase: &str) {
    use super::super::operations::ArrayLikeElementKind;
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = array_like_list_source(phase, property_keys);
    let program = compile(&source, "array-like-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let make = vm.intern_atom("makeList");
    let make = vm.own_property(vm.core.realm.globals, make).unwrap();
    let list = vm
        .call_value(&program, make, Value::UNDEFINED, &[])
        .unwrap();
    let weak = vm.core.heap.weak_handle(list).unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let kind = if property_keys {
        ArrayLikeElementKind::PropertyKey
    } else {
        ArrayLikeElementKind::Any
    };
    let result = vm.create_list_from_array_like(&program, list, kind);
    assert_array_like_outcome(&mut vm, &program, phase, property_keys, result);
    assert_array_like_reads(&mut vm, phase, property_keys);
    assert_eq!(
        vm.core.heap.root_count_for_test(),
        roots,
        "{phase}/{property_keys}"
    );
    assert_eq!(
        vm.call_stack.active_call_roots.len(),
        calls,
        "{phase}/{property_keys}"
    );
    vm.collect_now(&program);
    assert!(
        vm.core.heap.weak_value(weak).is_none(),
        "{phase}/{property_keys}"
    );
}

#[test]
fn array_like_list_roots_release_after_callback_completion() {
    for compile in [
        Engine::specialize as CompileFn,
        Engine::specialize_unspecialized,
    ] {
        for property_keys in [false, true] {
            for phase in [
                "accept",
                "length-throw",
                "coercion-throw",
                "element-throw",
                "invalid",
                "reserve",
            ] {
                check_array_like_list_phase(compile, property_keys, phase);
            }
        }
    }
}

fn own_enumeration_source(phase: &str) -> String {
    format!(
        r#"
                    var marker = {{kind:'{phase}'}};
                    function makeSource() {{return new Proxy({{}}, {{get ownKeys() {{
                        $262.gc(); return function() {{
                            $262.gc(); if ('{phase}' === 'own-keys-throw') throw marker;
                            return ['first','later',Symbol('ignored')];
                        }};
                    }}, getOwnPropertyDescriptor(object,key) {{
                        $262.gc(); if (key === 'later' && '{phase}' === 'descriptor-throw') throw marker;
                        return {{enumerable:true, configurable:true, writable:true, value:undefined}};
                    }}, get(object,key) {{
                        $262.gc(); if (key === 'later' && '{phase}' === 'get-throw') throw marker;
                        return {{rank:key === 'first' ? 42 : 43}};
                    }}}});}}
                "#
    )
}

fn enumeration_projection(kind: &str) -> EnumerableOwnPropertyKind {
    match kind {
        "keys" => EnumerableOwnPropertyKind::Key,
        "values" => EnumerableOwnPropertyKind::Value,
        _ => EnumerableOwnPropertyKind::KeyValue,
    }
}

/// Checks the enumerated `[key, value]` entries (or keys and values) of an own-enumeration result.
fn assert_enumerated_entries(
    vm: &mut Vm,
    program: &ResidualProgram,
    kind: &str,
    phase: &str,
    result: Value,
) {
    let values = vm.array_values(result).unwrap();
    assert_eq!(values.len(), 2, "{kind}/{phase}");
    for (index, value) in values.into_iter().enumerate() {
        if kind == "keys" {
            assert_eq!(
                vm.to_string(program, value).unwrap(),
                ["first", "later"][index]
            );
        } else {
            let value = if kind == "entries" {
                let pair = vm.array_values(value).unwrap();
                assert_eq!(
                    vm.to_string(program, pair[0]).unwrap(),
                    ["first", "later"][index]
                );
                pair[1]
            } else {
                value
            };
            let rank = vm.intern_atom("rank");
            assert_eq!(
                vm.own_property(value, rank),
                Some(Value::number(42.0 + index as f64))
            );
        }
    }
}

fn assert_own_enumeration_outcome(
    vm: &mut Vm,
    program: &ResidualProgram,
    kind: &str,
    phase: &str,
    result: Result<Value, JsError>,
) -> Option<WeakHandle> {
    let succeeds = phase == "accept" || (phase == "get-throw" && kind == "keys");
    if !succeeds {
        let marker = vm.intern_atom("marker");
        assert_eq!(
            result.unwrap_err().thrown_value(),
            vm.own_property(vm.core.realm.globals, marker)
        );
        return None;
    }
    let result = result.unwrap();
    assert_enumerated_entries(vm, program, kind, phase, result);
    Some(vm.core.heap.weak_handle(result).unwrap())
}

fn check_own_enumeration_phase(compile: CompileFn, kind: &str, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = own_enumeration_source(phase);
    let program = compile(&source, "enumeration-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let make = vm.intern_atom("makeSource");
    let make = vm.own_property(vm.core.realm.globals, make).unwrap();
    let source = vm
        .call_value(&program, make, Value::UNDEFINED, &[])
        .unwrap();
    let source_weak = vm.core.heap.weak_handle(source).unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.enumerable_own_properties(&program, source, enumeration_projection(kind));
    let result_weak = assert_own_enumeration_outcome(&mut vm, &program, kind, phase, result);
    assert_eq!(vm.core.heap.root_count_for_test(), roots, "{kind}/{phase}");
    assert_eq!(
        vm.call_stack.active_call_roots.len(),
        calls,
        "{kind}/{phase}"
    );
    vm.collect_now(&program);
    assert!(
        vm.core.heap.weak_value(source_weak).is_none(),
        "{kind}/{phase}"
    );
    if let Some(result_weak) = result_weak {
        assert!(
            vm.core.heap.weak_value(result_weak).is_none(),
            "{kind}/{phase}"
        );
    }
}

#[test]
fn own_enumeration_roots_release_after_callback_completion() {
    for compile in [
        Engine::specialize as CompileFn,
        Engine::specialize_unspecialized,
    ] {
        for kind in ["keys", "values", "entries"] {
            for phase in ["accept", "own-keys-throw", "descriptor-throw", "get-throw"] {
                check_own_enumeration_phase(compile, kind, phase);
            }
        }
    }
}

fn for_in_source(phase: &str) -> String {
    format!(
        r#"
                    function operand() {{
                        var object={{first:1,later:2}};
                        Object.defineProperty(object,'hidden',{{value:4,enumerable:false,configurable:true}});
                        var source=new Proxy(object,{{
                            get ownKeys() {{$262.gc();if ('{phase}'==='keys-getter') throw {{kind:'keys-getter'}};
                                return function(object) {{$262.gc();if ('{phase}'==='keys') throw {{kind:'keys'}};return Reflect.ownKeys(object);}};
                            }},
                            get getOwnPropertyDescriptor() {{$262.gc();if ('{phase}'==='descriptor-getter') throw {{kind:'descriptor-getter'}};
                                return function(object,key) {{$262.gc();if ('{phase}'==='descriptor') throw {{kind:'descriptor'}};return Reflect.getOwnPropertyDescriptor(object,key);}};
                            }},
                            get getPrototypeOf() {{$262.gc();if ('{phase}'==='prototype-getter') throw {{kind:'prototype-getter'}};
                                return function() {{$262.gc();if ('{phase}'==='prototype') throw {{kind:'prototype'}};
                                    if ('{phase}'==='cycle') return source;
                                    return new Proxy({{inherited:3,hidden:5}},{{
                                        ownKeys(object) {{$262.gc();return Reflect.ownKeys(object);}},
                                        getOwnPropertyDescriptor(object,key) {{$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);}},
                                        getPrototypeOf() {{$262.gc();return null;}}
                                    }});
                                }};
                            }}
                        }});
                        return source;
                    }}
                "#
    )
}

/// The property key a `for-in` phase looks up (or snapshots) on the operand.
fn for_in_key_name(phase: &str) -> &'static str {
    match phase {
        "shadow" => "hidden",
        "missing" => "absent",
        _ => "inherited",
    }
}

fn for_in_result(
    vm: &mut Vm,
    program: &ResidualProgram,
    query: bool,
    source: Value,
    key: Value,
) -> Result<Value, JsError> {
    if query {
        vm.object_for_in_key_is_enumerable(program, source, key)
            .map(Vm::integrity_bool)
    } else {
        vm.object_for_in_keys(program, source)
    }
}

/// Checks the key snapshot of a `for-in` enumeration and keeps a weak handle to it.
fn assert_for_in_key_snapshot(
    vm: &mut Vm,
    program: &ResidualProgram,
    phase: &str,
    result: Value,
) -> WeakHandle {
    let elements = vm
        .heap
        .array_elements(result)
        .map(|elements| elements.to_vec())
        .expect("key snapshot");
    let names = elements
        .into_iter()
        .map(|key| vm.to_string(program, key).unwrap())
        .collect::<Vec<_>>();
    let expected = if phase == "cycle" {
        vec!["first", "later"]
    } else {
        vec!["first", "later", "inherited"]
    };
    assert_eq!(names, expected);
    vm.core.heap.weak_handle(result).unwrap()
}

fn assert_for_in_outcome(
    vm: &mut Vm,
    program: &ResidualProgram,
    query: bool,
    phase: &str,
    result: Result<Value, JsError>,
) -> Option<WeakHandle> {
    match result {
        Ok(result) if query => {
            assert_eq!(result, Vm::integrity_bool(phase == "success"));
            None
        }
        Ok(result) => Some(assert_for_in_key_snapshot(vm, program, phase, result)),
        Err(error) => {
            let atom = vm.intern_atom("kind");
            let kind = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(program, kind).unwrap(), phase);
            None
        }
    }
}

fn check_for_in_phase(compile: CompileFn, query: bool, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = for_in_source(phase);
    let program = compile(&source, "for-in-native-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let atom = vm.intern_atom("operand");
    let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let source = vm
        .call_value(&program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let source_handle = vm.core.heap.weak_handle(source).unwrap();
    let key = vm.core.heap.alloc_string(for_in_key_name(phase).into());
    let key_handle = vm.core.heap.weak_handle(key).unwrap();
    // Snapshot collection has no key input to keep alive.
    let key_root = (!query).then(|| vm.core.heap.root(key));
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = for_in_result(&mut vm, &program, query, source, key);
    let succeeds = matches!(phase, "success" | "cycle" | "shadow" | "missing");
    assert_eq!(result.is_ok(), succeeds, "query={query} {phase}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    let result_handle = assert_for_in_outcome(&mut vm, &program, query, phase, result);
    if let Some(root) = key_root {
        vm.core.heap.release_root(root);
    }
    vm.collect_now(&program);
    assert!(vm.core.heap.weak_value(source_handle).is_none());
    assert!(vm.core.heap.weak_value(key_handle).is_none());
    if let Some(handle) = result_handle {
        assert!(vm.core.heap.weak_value(handle).is_none());
    }
}

#[test]
fn for_in_roots_release_after_prototype_and_key_callbacks() {
    for compile in [
        Engine::specialize as CompileFn,
        Engine::specialize_unspecialized,
    ] {
        for query in [false, true] {
            for phase in [
                "success",
                "keys-getter",
                "keys",
                "descriptor-getter",
                "descriptor",
                "prototype-getter",
                "prototype",
                "cycle",
                "shadow",
                "missing",
            ] {
                if query && matches!(phase, "keys-getter" | "keys") {
                    continue;
                }
                check_for_in_phase(compile, query, phase);
            }
        }
    }
}
