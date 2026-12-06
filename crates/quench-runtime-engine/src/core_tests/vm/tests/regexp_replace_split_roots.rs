//! VM regressions: regexp replace split roots.

use super::*;

type CompileFn =
    fn(&str, &str) -> Result<quench_runtime::ResidualProgram, Vec<quench_runtime::Diagnostic>>;

/// Replace cases: whether the replacer is callable, and the phases at which it can throw.
const REPLACE_CASES: [(bool, &[&str]); 2] = [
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
        ],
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
        ],
    ),
];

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
                check_split_case(compile, phase, abrupt);
            }
        }
    }
}

fn split_case_source(phase: &str, abrupt: bool) -> String {
    format!(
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
    )
}

/// The receiver, input and limit of a split case. The receiver and input are unrooted once the limit exists.
fn split_case_values(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
) -> (Value, Value, Value) {
    let factory = vm.intern_atom("receiver");
    let factory = vm.own_property(vm.core.realm.globals, factory).unwrap();
    let receiver = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let input = vm.core.heap.alloc_string("a,b,c".into());
    let receiver_root = vm.core.heap.root(receiver);
    let input_root = vm.core.heap.root(input);
    let factory = vm.intern_atom("limit");
    let factory = vm.own_property(vm.core.realm.globals, factory).unwrap();
    let limit = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    vm.core.heap.release_root(receiver_root);
    vm.core.heap.release_root(input_root);
    (receiver, input, limit)
}

fn check_split_case(compile: CompileFn, phase: &str, abrupt: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = split_case_source(phase, abrupt);
    let program = compile(&source, "regexp-split-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let (receiver, input, limit) = split_case_values(&mut vm, &program);
    let handles = [receiver, input, limit].map(|v| vm.core.heap.weak_handle(v).unwrap());
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let outcome = vm.regexp_symbol_split(&program, receiver, &[input, limit]);
    assert_eq!(outcome.is_ok(), !abrupt, "{phase}/{abrupt}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    for (handle, value) in handles.iter().zip([receiver, input, limit]) {
        assert_eq!(
            vm.core.heap.weak_value(*handle),
            Some(value),
            "{phase}/{abrupt}"
        );
    }
    match outcome {
        Ok(array) => assert_split_array(&mut vm, &program, array, phase),
        Err(error) => {
            let atom = vm.intern_atom("kind");
            let kind = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
        }
    }
    vm.collect_now(&program);
    for handle in handles {
        assert!(
            vm.core.heap.weak_value(handle).is_none(),
            "{phase}/{abrupt}"
        );
    }
}

/// Checks the split pieces and the captured tags of a split result, which stays rooted while the program collects.
fn assert_split_array(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    array: Value,
    phase: &str,
) {
    let array_root = vm.core.heap.root(array);
    vm.collect_now(program);
    for (index, expected) in [(0, "a"), (3, "b"), (6, "c")] {
        let value = vm
            .get_index(program, array, Value::number(index as f64))
            .unwrap();
        assert_eq!(vm.to_string(program, value).unwrap(), expected, "{phase}");
    }
    for (index, expected) in [(1, 42.0), (2, 43.0), (4, 42.0), (5, 43.0)] {
        let value = vm
            .get_index(program, array, Value::number(index as f64))
            .unwrap();
        let tag = vm.intern_atom("tag");
        assert_eq!(
            vm.own_property(value, tag).and_then(Value::as_number),
            Some(expected),
            "{phase}/{index}"
        );
    }
    vm.core.heap.release_root(array_root);
}

#[test]
fn regexp_replace_roots_inputs_results_and_converted_captures() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (callable, phases) in REPLACE_CASES {
            for phase in phases {
                for abrupt in [false, true] {
                    check_replace_case(compile, callable, phase, abrupt);
                }
            }
        }
    }
}

fn replace_case_source(callable: bool, phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                    function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function input(){{return {{[Symbol.toPrimitive](hint){{hit('input');if(hint!=='string')throw {{kind:'input-hint'}};return 'a-a';}}}};}}
                    function replacement(){{if(!{callable})return {{[Symbol.toPrimitive](hint){{hit('replacement');return '$<x>';}}}};return function(matched,capture,missing,index,input,groups){{hit('call');if(matched!=='a'||capture!=='C'||missing!==undefined||index!==0||input!=='a-a'||groups.tag!==44)throw {{kind:'arguments'}};return {{[Symbol.toPrimitive](hint){{hit('return-string');return 'X';}}}};}};}}
                    function receiver(){{var calls=0;return {{get flags(){{hit('flags');return {{[Symbol.toPrimitive](hint){{hit('flags-string');return 'g';}}}};}},set lastIndex(value){{hit('set-index');}},exec(input){{hit('exec');if(input!=='a-a')throw {{kind:'exec-input'}};if(calls++>0)return null;return {{get 0(){{hit('matched');return {{[Symbol.toPrimitive](hint){{hit('matched-string');return 'a';}}}};}},get length(){{hit('length');return {{[Symbol.toPrimitive](hint){{hit('length-number');if(hint!=='number')throw {{kind:'length-hint'}};return 3;}}}};}},get index(){{hit('index');return {{[Symbol.toPrimitive](hint){{hit('index-number');if(hint!=='number')throw {{kind:'index-hint'}};return 0;}}}};}},get 1(){{hit('capture');return {{[Symbol.toPrimitive](hint){{hit('capture-string');return 'C';}}}};}},get groups(){{hit('groups');return {{tag:44,get x(){{hit('group');return {{[Symbol.toPrimitive](hint){{hit('group-string');return 'X';}}}};}}}};}}}};}}}};}}
                "#
    )
}

/// The receiver, input and replacer factory values of a replace case, released once returned.
fn replace_case_values(vm: &mut Vm, program: &quench_runtime::ResidualProgram) -> Vec<Value> {
    let mut values = Vec::new();
    let mut owners = Vec::new();
    for name in ["receiver", "input", "replacement"] {
        let atom = vm.intern_atom(name);
        let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
        let value = vm
            .call_value(program, factory, Value::UNDEFINED, &[])
            .unwrap();
        values.push(value);
        owners.push(vm.core.heap.root(value));
    }
    for owner in owners {
        vm.core.heap.release_root(owner);
    }
    values
}

fn check_replace_case(compile: CompileFn, callable: bool, phase: &str, abrupt: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = replace_case_source(callable, phase, abrupt);
    let program = compile(&source, "regexp-replace-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let values = replace_case_values(&mut vm, &program);
    let handles = values
        .iter()
        .map(|v| vm.core.heap.weak_handle(*v).unwrap())
        .collect::<Vec<_>>();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let outcome = vm.regexp_symbol_replace(&program, values[0], &values[1..]);
    assert_eq!(outcome.is_ok(), !abrupt, "{callable}/{phase}/{abrupt}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    for (handle, value) in handles.iter().zip(&values) {
        assert_eq!(vm.core.heap.weak_value(*handle), Some(*value));
    }
    match outcome {
        Ok(value) => assert_eq!(vm.to_string(&program, value).unwrap(), "X-a"),
        Err(error) => {
            let atom = vm.intern_atom("kind");
            let value = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(&program, value).unwrap(), phase);
        }
    }
    vm.collect_now(&program);
    for handle in handles {
        assert!(vm.core.heap.weak_value(handle).is_none());
    }
}
