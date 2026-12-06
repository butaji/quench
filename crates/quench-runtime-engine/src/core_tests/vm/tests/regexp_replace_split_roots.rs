//! VM regressions: regexp replace split roots.

use super::*;

#[test]
fn regexp_split_roots_inputs_matcher_results_and_accumulated_captures() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "limit",
            "set",
            "exec-get",
            "exec",
            "index",
            "index-number",
            "length",
            "length-number",
            "capture1",
            "capture2",
            "second-exec",
        ] {
            for abrupt in [false, true] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = format!(
                    r#"
                    function hit(name) {{if (name==='{phase}') {{$262.gc();if ({abrupt}) throw {{kind:name}};}}}}
                    function capture(tag) {{return {{tag:tag}};}}
                    function result() {{return {{
                        get length() {{hit('length');return {{valueOf() {{hit('length-number');return 3;}}}};}},
                        get 1() {{hit('capture1');return capture(42);}},
                        get 2() {{hit('capture2');return capture(43);}}
                    }};}}
                    function matcher() {{var index=0,matched=0;return {{
                        set lastIndex(value) {{hit('set');index=value;}},
                        get lastIndex() {{hit('index');return {{valueOf() {{hit('index-number');return index;}}}};}},
                        get exec() {{hit('exec-get');return function(input) {{hit('exec');if (input!=='a,b,c') throw {{kind:'input'}};if (index===1||index===3) {{if (matched++) hit('second-exec');index++;return result();}}return null;}};}}
                    }};}}
                    function receiver() {{return {{constructor:{{[Symbol.species]:function Species() {{return matcher();}}}},flags:'g'}};}}
                    function limit() {{return {{valueOf() {{hit('limit');return 100;}}}};}}
                "#
                );
                let program = compile(&source, "regexp-split-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let factory = vm.intern_atom("receiver");
                let factory = vm.own_property(vm.realm.globals, factory).unwrap();
                let receiver = vm
                    .call_value(&program, factory, Value::UNDEFINED, &[])
                    .unwrap();
                let input = vm.heap.alloc_string("a,b,c".into());
                let receiver_root = vm.heap.root(receiver);
                let input_root = vm.heap.root(input);
                let factory = vm.intern_atom("limit");
                let factory = vm.own_property(vm.realm.globals, factory).unwrap();
                let limit = vm
                    .call_value(&program, factory, Value::UNDEFINED, &[])
                    .unwrap();
                vm.heap.release_root(receiver_root);
                vm.heap.release_root(input_root);
                let handles = [receiver, input, limit].map(|v| vm.heap.weak_handle(v).unwrap());
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let outcome = vm.regexp_symbol_split(&program, receiver, &[input, limit]);
                assert_eq!(outcome.is_ok(), !abrupt, "{phase}/{abrupt}");
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                for (handle, value) in handles.iter().zip([receiver, input, limit]) {
                    assert_eq!(vm.heap.weak_value(*handle), Some(value), "{phase}/{abrupt}");
                }
                match outcome {
                    Ok(array) => {
                        let array_root = vm.heap.root(array);
                        vm.collect_now(&program);
                        for (index, expected) in [(0, "a"), (3, "b"), (6, "c")] {
                            let value = vm
                                .get_index(&program, array, Value::number(index as f64))
                                .unwrap();
                            assert_eq!(vm.to_string(&program, value).unwrap(), expected, "{phase}");
                        }
                        for (index, expected) in [(1, 42.0), (2, 43.0), (4, 42.0), (5, 43.0)] {
                            let value = vm
                                .get_index(&program, array, Value::number(index as f64))
                                .unwrap();
                            let tag = vm.intern_atom("tag");
                            assert_eq!(
                                vm.own_property(value, tag).and_then(Value::as_number),
                                Some(expected),
                                "{phase}/{index}"
                            );
                        }
                        vm.heap.release_root(array_root);
                    }
                    Err(error) => {
                        let kind = vm.intern_atom("kind");
                        let kind = vm
                            .own_property(error.thrown_value().unwrap(), kind)
                            .unwrap();
                        assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
                    }
                }
                vm.collect_now(&program);
                for handle in handles {
                    assert!(vm.heap.weak_value(handle).is_none(), "{phase}/{abrupt}");
                }
            }
        }
    }
}

#[test]
fn regexp_replace_roots_inputs_results_and_converted_captures() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (callable, phases) in [
            (
                false,
                &[
                    "input",
                    "replacement",
                    "flags",
                    "flags-string",
                    "set-index",
                    "exec",
                    "matched",
                    "matched-string",
                    "length",
                    "length-number",
                    "index",
                    "index-number",
                    "capture",
                    "capture-string",
                    "groups",
                    "group",
                    "group-string",
                ][..],
            ),
            (
                true,
                &[
                    "input",
                    "flags",
                    "flags-string",
                    "set-index",
                    "exec",
                    "matched",
                    "matched-string",
                    "length",
                    "length-number",
                    "index",
                    "index-number",
                    "capture",
                    "capture-string",
                    "groups",
                    "call",
                    "return-string",
                ][..],
            ),
        ] {
            for phase in phases {
                for abrupt in [false, true] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = format!(
                        r#"
                    function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function input(){{return {{[Symbol.toPrimitive](hint){{hit('input');if(hint!=='string')throw {{kind:'input-hint'}};return 'a-a';}}}};}}
                    function replacement(){{if(!{callable})return {{[Symbol.toPrimitive](hint){{hit('replacement');return '$<x>';}}}};return function(matched,capture,missing,index,input,groups){{hit('call');if(matched!=='a'||capture!=='C'||missing!==undefined||index!==0||input!=='a-a'||groups.tag!==44)throw {{kind:'arguments'}};return {{[Symbol.toPrimitive](hint){{hit('return-string');return 'X';}}}};}};}}
                    function receiver(){{var calls=0;return {{get flags(){{hit('flags');return {{[Symbol.toPrimitive](hint){{hit('flags-string');return 'g';}}}};}},set lastIndex(value){{hit('set-index');}},exec(input){{hit('exec');if(input!=='a-a')throw {{kind:'exec-input'}};if(calls++>0)return null;return {{get 0(){{hit('matched');return {{[Symbol.toPrimitive](hint){{hit('matched-string');return 'a';}}}};}},get length(){{hit('length');return {{[Symbol.toPrimitive](hint){{hit('length-number');if(hint!=='number')throw {{kind:'length-hint'}};return 3;}}}};}},get index(){{hit('index');return {{[Symbol.toPrimitive](hint){{hit('index-number');if(hint!=='number')throw {{kind:'index-hint'}};return 0;}}}};}},get 1(){{hit('capture');return {{[Symbol.toPrimitive](hint){{hit('capture-string');return 'C';}}}};}},get groups(){{hit('groups');return {{tag:44,get x(){{hit('group');return {{[Symbol.toPrimitive](hint){{hit('group-string');return 'X';}}}};}}}};}}}};}}}};}}
                "#
                    );
                    let program = compile(&source, "regexp-replace-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let mut values = Vec::new();
                    let mut owners = Vec::new();
                    for name in ["receiver", "input", "replacement"] {
                        let atom = vm.intern_atom(name);
                        let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                        let value = vm
                            .call_value(&program, factory, Value::UNDEFINED, &[])
                            .unwrap();
                        values.push(value);
                        owners.push(vm.heap.root(value));
                    }
                    for owner in owners {
                        vm.heap.release_root(owner);
                    }
                    let handles = values
                        .iter()
                        .map(|v| vm.heap.weak_handle(*v).unwrap())
                        .collect::<Vec<_>>();
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let outcome = vm.regexp_symbol_replace(&program, values[0], &values[1..]);
                    assert_eq!(outcome.is_ok(), !abrupt, "{callable}/{phase}/{abrupt}");
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    for (handle, value) in handles.iter().zip(&values) {
                        assert_eq!(vm.heap.weak_value(*handle), Some(*value));
                    }
                    match outcome {
                        Ok(value) => assert_eq!(vm.to_string(&program, value).unwrap(), "X-a"),
                        Err(error) => {
                            let atom = vm.intern_atom("kind");
                            let value = vm
                                .own_property(error.thrown_value().unwrap(), atom)
                                .unwrap();
                            assert_eq!(vm.to_string(&program, value).unwrap(), *phase);
                        }
                    }
                    vm.collect_now(&program);
                    for handle in handles {
                        assert!(vm.heap.weak_value(handle).is_none());
                    }
                }
            }
        }
    }
}
