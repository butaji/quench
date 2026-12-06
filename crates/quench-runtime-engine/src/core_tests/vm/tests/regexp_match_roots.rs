//! VM regressions: regexp match roots.

use super::*;

type CompileFn =
    fn(&str, &str) -> Result<quench_runtime::ResidualProgram, Vec<quench_runtime::Diagnostic>>;

/// Iterator advance cases: whether the matcher uses the full (surrogate) input, and its phases.
const ITERATOR_ADVANCE_CASES: [(bool, &[&str]); 2] = [
    (false, &["success"]),
    (
        true,
        &[
            "success", "exec", "match", "coercion", "index", "numeric", "setter", "done",
        ],
    ),
];

#[test]
fn regression_collection_preserves_unused_regexp_iterator_prototype() {
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(
            "function later() { print((/a/g)[Symbol.matchAll]('a').next().value[0]); }",
            "regexp-after-collection.js",
        )
        .unwrap();
        vm.execute(&program).unwrap();
        let atom = vm.intern_atom("later");
        let callback = vm.own_property(vm.core.realm.globals, atom).unwrap();
        let root = vm.root(callback);
        vm.collect_now(&program);
        vm.enqueue_job(vm.root_value(root).unwrap(), vec![]);
        if let Err(error) = vm.drain_jobs(&program) {
            panic!("{mode}: {}", vm.format_error(&program, &error));
        }
        assert_eq!(output.borrow().as_slice(), ["a"], "{mode}");
        assert!(vm.release_root(root));
    }
}

#[test]
fn regexp_match_all_creation_roots_fresh_species_matcher_and_inputs() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in ["success", "flags", "construct", "index", "setter"] {
            check_match_all_creation_case(compile, phase);
        }
    }
}

fn match_all_creation_source(phase: &str) -> String {
    format!(
        r#"
                function speciesFactory() {{return function Species() {{$262.gc();if ('{phase}'==='construct') throw {{kind:'construct'}};return matcherFactory();}};}}
                function matcherFactory() {{return {{exec() {{return null;}},set lastIndex(value) {{$262.gc();if ('{phase}'==='setter') throw {{kind:'setter'}};}}}};}}
                function source() {{return {{
                    get constructor() {{$262.gc();return {{[Symbol.species]:speciesFactory()}};}},
                    get flags() {{$262.gc();if ('{phase}'==='flags') throw {{kind:'flags'}};return 'g';}},
                    get lastIndex() {{$262.gc();if ('{phase}'==='index') throw {{kind:'index'}};return {{[Symbol.toPrimitive]() {{$262.gc();return 0;}}}};}}
                }};}}
            "#
    )
}

fn check_match_all_creation_case(compile: CompileFn, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = match_all_creation_source(phase);
    let program = compile(&source, "match-all-creation-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let receiver = match_all_receiver(&mut vm, &program);
    let input = vm.core.heap.alloc_string("a".into());
    let handles = [receiver, input].map(|v| vm.core.heap.weak_handle(v).unwrap());
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.regexp_symbol_match_all(&program, receiver, &[input]);
    assert_eq!(result.is_ok(), phase == "success", "{phase}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    for (handle, value) in handles.iter().zip([receiver, input]) {
        assert_eq!(vm.core.heap.weak_value(*handle), Some(value), "{phase}");
    }
    match result {
        Ok(iterator) => {
            assert_match_all_iterator_roots(&mut vm, &program, iterator, &handles, input)
        }
        Err(error) => {
            let atom = vm.intern_atom("kind");
            let kind = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
            vm.collect_now(&program);
            for handle in handles {
                assert!(vm.core.heap.weak_value(handle).is_none());
            }
        }
    }
}

/// Checks that a match-all iterator keeps the string it matches but not the receiver, and drops both with its root.
fn assert_match_all_iterator_roots(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    iterator: Value,
    handles: &[quench_runtime::heap::WeakHandle; 2],
    input: Value,
) {
    let matcher = match vm.core.heap.iterator(iterator) {
        Some(quench_runtime::heap::IteratorRecord { source, .. }) => *source,
        _ => panic!("regexp iterator"),
    };
    assert!(vm.is_object_like(matcher));
    let matcher_handle = vm.core.heap.weak_handle(matcher).unwrap();
    let owner = vm.core.heap.root(iterator);
    vm.collect_now(program);
    assert_eq!(vm.core.heap.weak_value(matcher_handle), Some(matcher));
    // The iterator keeps the string it matches, not the receiver.
    assert!(
        vm.core.heap.weak_value(handles[0]).is_none()
            && vm.core.heap.weak_value(handles[1]) == Some(input)
    );
    vm.core.heap.release_root(owner);
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(matcher_handle).is_none());
    assert!(vm.core.heap.weak_value(handles[1]).is_none());
}

fn match_all_receiver(vm: &mut Vm, program: &quench_runtime::ResidualProgram) -> Value {
    let atom = vm.intern_atom("source");
    let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
    vm.call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap()
}

#[test]
fn regexp_iterator_advance_roots_fresh_exec_result_and_restores_scopes() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (full, phases) in ITERATOR_ADVANCE_CASES {
            for &phase in phases {
                check_iterator_advance_case(compile, full, phase);
            }
        }
    }
}

fn iterator_advance_source(full: bool, phase: &str) -> String {
    let input_code = if full { 55296 } else { 97 };
    format!(
        r#"
                function execute(input) {{$262.gc();if (input.charCodeAt(0)!=={input_code}) throw {{kind:'input'}};return '{phase}'==='done'?null:resultFactory();}}
                function resultFactory() {{return {{tag:42,get 0() {{$262.gc();if ('{phase}'==='match') throw {{kind:'match'}};
                    return {full}?{{[Symbol.toPrimitive]() {{$262.gc();if ('{phase}'==='coercion') throw {{kind:'coercion'}};return '';}}}}:'';
                }}}};}}
                function numeric() {{return {{[Symbol.toPrimitive]() {{$262.gc();if ('{phase}'==='numeric') throw {{kind:'numeric'}};return 0;}}}};}}
                function matcher() {{if (!{full}) return {{exec:execute,lastIndex:{{valueOf() {{$262.gc();return 0;}}}}}};return {{
                    get exec() {{$262.gc();if ('{phase}'==='exec') throw {{kind:'exec'}};return execute;}},
                    get lastIndex() {{$262.gc();if ('{phase}'==='index') throw {{kind:'index'}};return numeric();}},
                    set lastIndex(value) {{$262.gc();if ('{phase}'==='setter') throw {{kind:'setter'}};}}
                }};}}
            "#
    )
}

/// Builds the matcher factory's value and a global RegExp string iterator over it and the input.
fn advance_case_iterator(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    full: bool,
) -> (Value, Value) {
    let atom = vm.intern_atom("matcher");
    let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let matcher = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let input = vm.core.heap.alloc_string(JsString::from_units(if full {
        &[0xd800, 97]
    } else {
        &[97]
    }));
    (matcher, match_all_iterator(vm, matcher, input))
}

fn check_iterator_advance_case(compile: CompileFn, full: bool, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = iterator_advance_source(full, phase);
    let program = compile(&source, "regexp-iterator-advance-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let (matcher, iterator) = advance_case_iterator(&mut vm, &program, full);
    let handles = [matcher, iterator].map(|v| vm.core.heap.weak_handle(v).unwrap());
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.iterator_next(&program, iterator);
    assert_eq!(
        result.is_ok(),
        matches!(phase, "success" | "done"),
        "{phase}"
    );
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    let result_handle = check_advance_result(&mut vm, &program, result, phase);
    for (handle, value) in handles.iter().zip([matcher, iterator]) {
        assert_eq!(vm.core.heap.weak_value(*handle), Some(value));
    }
    assert!(matches!(
        vm.core.heap.iterator(iterator),
        Some(quench_runtime::heap::IteratorRecord { done, .. }) if *done == (phase == "done")
    ));
    vm.collect_now(&program);
    for handle in handles.into_iter().chain(result_handle) {
        assert!(vm.core.heap.weak_value(handle).is_none());
    }
}

/// Checks the result of one advance: a fresh iterator result, or the thrown kind. Returns its handle.
fn check_advance_result(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    result: Result<Value, JsError>,
    phase: &str,
) -> Option<quench_runtime::heap::WeakHandle> {
    match result {
        Ok(result) => {
            assert_iterator_result(vm, result, phase);
            Some(vm.core.heap.weak_handle(result).unwrap())
        }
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

/// Checks that an iterator result is done exactly in the `done` phase, and carries tag 42 otherwise.
fn assert_iterator_result(vm: &mut Vm, result: Value, phase: &str) {
    let done = vm.intern_atom("done");
    assert_eq!(
        vm.own_property(result, done),
        Some(if phase == "done" {
            Value::TRUE
        } else {
            Value::FALSE
        })
    );
    if phase != "done" {
        let atom = vm.intern_atom("value");
        let matched = vm.own_property(result, atom).unwrap();
        let tag = vm.intern_atom("tag");
        assert_eq!(
            vm.own_property(matched, tag).unwrap().as_number(),
            Some(42.0)
        );
    }
}

/// A RegExp string iterator over `matcher` and `input`, global and unicode.
fn match_all_iterator(vm: &mut Vm, matcher: Value, input: Value) -> Value {
    vm.core
        .heap
        .alloc_iterator(quench_runtime::heap::IteratorRecord {
            object: Vm::empty_object(vm.iteration_prototypes.regexp_string_iterator_proto),
            source: matcher,
            kind: super::super::IteratorKind::RegExpStringMatchAll,
            index: 0,
            done: false,
            ext: quench_runtime::heap::IteratorExt {
                helper: Some(Box::new(
                    quench_runtime::heap::IteratorHelper::RegExpStringMatchAll {
                        input,
                        global: true,
                        unicode: true,
                    },
                )),
                ..Default::default()
            },
        })
}

/// The `receiver` and `input` factory values of a search or match case.
fn receiver_and_input(vm: &mut Vm, program: &quench_runtime::ResidualProgram) -> (Value, Value) {
    let factory = vm.intern_atom("receiver");
    let factory = vm.own_property(vm.core.realm.globals, factory).unwrap();
    let receiver = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let receiver_root = vm.core.heap.root(receiver);
    let factory = vm.intern_atom("input");
    let factory = vm.own_property(vm.core.realm.globals, factory).unwrap();
    let input = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    vm.core.heap.release_root(receiver_root);
    (receiver, input)
}

#[test]
fn regexp_search_roots_saved_index_and_fresh_result_across_callbacks() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "input", "previous", "reset", "exec-get", "exec", "current", "restore", "index",
        ] {
            for abrupt in [false, true] {
                check_search_case(compile, phase, abrupt);
            }
        }
    }
}

fn search_case_source(phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                    function hit(name) {{if(name==='{phase}') {{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function previous() {{return {{tag:41,valueOf() {{throw {{kind:'coerced-previous'}};}}}};}}
                    function result() {{return {{get index() {{hit('index');return 43;}}}};}}
                    function receiver() {{var reads=0;return {{
                        get lastIndex() {{if(reads++===0) {{hit('previous');return previous();}}hit('current');return 1;}},
                        set lastIndex(value) {{if(value===0)hit('reset');else {{hit('restore');if(value.tag!==41)throw {{kind:'previous-value'}};}}}},
                        get exec() {{hit('exec-get');return function(input) {{hit('exec');if(input!=='a')throw {{kind:'input-value'}};return result();}};}}
                    }};}}
                    function input() {{return {{[Symbol.toPrimitive](hint) {{hit('input');if(hint!=='string')throw {{kind:'input-hint'}};return 'a';}}}};}}
                "#
    )
}

fn check_search_case(compile: CompileFn, phase: &str, abrupt: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = search_case_source(phase, abrupt);
    let program = compile(&source, "regexp-search-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let (receiver, input) = receiver_and_input(&mut vm, &program);
    let handles = [receiver, input].map(|v| vm.core.heap.weak_handle(v).unwrap());
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let outcome = vm.regexp_symbol_search(&program, receiver, &[input]);
    assert_eq!(outcome.is_ok(), !abrupt, "{phase}/{abrupt}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    for (handle, value) in handles.iter().zip([receiver, input]) {
        assert_eq!(
            vm.core.heap.weak_value(*handle),
            Some(value),
            "{phase}/{abrupt}"
        );
    }
    match outcome {
        Ok(value) => assert_eq!(value.as_number(), Some(43.0), "{phase}"),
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

#[test]
fn regexp_match_roots_input_and_accumulated_strings_across_callbacks() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "input",
            "flags",
            "flags-string",
            "reset",
            "exec-get",
            "exec",
            "match",
            "match-string",
            "index",
            "index-number",
            "advance",
            "second-exec",
        ] {
            for abrupt in [false, true] {
                check_match_case(compile, phase, abrupt);
            }
        }
    }
}

fn match_case_source(phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                    function hit(name) {{if(name==='{phase}') {{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function result(text) {{return {{get 0() {{hit('match');return {{[Symbol.toPrimitive](hint) {{hit('match-string');if(hint!=='string')throw {{kind:'match-hint'}};return text;}}}};}}}};}}
                    function receiver() {{var index=0,writes=0,calls=0;return {{
                        get flags() {{hit('flags');return {{[Symbol.toPrimitive](hint) {{hit('flags-string');if(hint!=='string')throw {{kind:'flags-hint'}};return 'g';}}}};}},
                        set lastIndex(value) {{hit(writes++===0?'reset':'advance');index=value;}},
                        get lastIndex() {{hit('index');return {{[Symbol.toPrimitive](hint) {{hit('index-number');if(hint!=='number')throw {{kind:'index-hint'}};return index;}}}};}},
                        get exec() {{hit('exec-get');return function(input) {{hit('exec');if(input!=='a')throw {{kind:'input-value'}};calls++;if(calls===4) {{hit('second-exec');return null;}}return result(calls===1?'A':calls===2?'':'B');}};}}
                    }};}}
                    function input() {{return {{[Symbol.toPrimitive](hint) {{hit('input');if(hint!=='string')throw {{kind:'input-hint'}};return 'a';}}}};}}
                "#
    )
}

fn check_match_case(compile: CompileFn, phase: &str, abrupt: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = match_case_source(phase, abrupt);
    let program = compile(&source, "regexp-match-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let (receiver, input) = receiver_and_input(&mut vm, &program);
    let handles = [receiver, input].map(|v| vm.core.heap.weak_handle(v).unwrap());
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let outcome = vm.regexp_symbol_match(&program, receiver, &[input]);
    assert_eq!(outcome.is_ok(), !abrupt, "{phase}/{abrupt}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    for (handle, value) in handles.iter().zip([receiver, input]) {
        assert_eq!(
            vm.core.heap.weak_value(*handle),
            Some(value),
            "{phase}/{abrupt}"
        );
    }
    match outcome {
        Ok(array) => assert_match_array(&mut vm, &program, array, phase),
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

/// Checks the match array's accumulated strings, which stay rooted while the program collects.
fn assert_match_array(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    array: Value,
    phase: &str,
) {
    let root = vm.core.heap.root(array);
    vm.collect_now(program);
    for (index, text) in ["A", "", "B"].iter().enumerate() {
        let value = vm
            .get_index(program, array, Value::number(index as f64))
            .unwrap();
        assert_eq!(
            vm.to_string(program, value).unwrap(),
            *text,
            "{phase}/{index}"
        );
    }
    vm.core.heap.release_root(root);
}
