//! VM regressions: intl format roots.

use super::*;

/// The script whose list-format iterators and step getters throw or close at `phase`.
fn list_format_source(method: &str, phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                    var trace=[];
                    function hit(name){{trace.push(name);if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function step(index){{return {{get done(){{hit('done');return index===2;}},get value(){{hit('value');return index===0?'A':'B';}}}};}}
                    function next(){{hit('next');return step(this.index++);}}
                    function source(){{return {{get [Symbol.iterator](){{hit('iterator');return function(){{hit('factory');return {{index:0,get next(){{hit('get-next');return next;}},return(){{throw 'closed step failure';}}}};}};}}}};}}
                    function formatter(){{return new Intl.ListFormat('en');}}
                    function invoke(formatter,source){{return formatter['{method}'](source);}}
                    function inspect(value){{return (typeof value==='string'?value:value.map(part=>part.value).join(''))+'|'+trace.join(',');}}
                    "#
    )
}

#[test]
fn list_format_roots_fresh_iterators_across_step_getters() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for method in ["format", "formatToParts"] {
            for phase in ["done", "value", "iterator", "factory", "get-next", "next"] {
                for abrupt in [false, true] {
                    let source = list_format_source(method, phase, abrupt);
                    let program = compile(&source, "list-format-iterator-views.js").unwrap();
                    check_list_format(&program, method, phase, abrupt);
                }
            }
        }
    }
}

/// Invokes `invoke(formatter, source)` over fresh inputs at `phase` and checks its roots, the
/// result and the release of the inputs.
fn check_list_format(
    program: &quench_runtime::ResidualProgram,
    method: &str,
    phase: &str,
    abrupt: bool,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let (inputs, owners) = list_format_inputs(&mut vm, program);
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let atom = vm.intern_atom("invoke");
    let function = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let result = vm.call_value(program, function, Value::UNDEFINED, &inputs);
    assert_eq!(result.is_ok(), !abrupt, "{method}/{phase}/{abrupt}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    match result {
        Ok(value) => assert_list_format_output(&mut vm, program, value, method, phase),
        Err(error) => {
            let atom = vm.intern_atom("kind");
            let value = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(program, value).unwrap(), phase);
        }
    }
    for owner in owners {
        vm.core.heap.release_root(owner);
    }
    vm.collect_now(program);
}

/// The formatter and the iterable source of a list format, with their roots.
fn list_format_inputs(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
) -> (Vec<Value>, Vec<quench_runtime::RootId>) {
    let mut inputs = Vec::new();
    let mut owners = Vec::new();
    for name in ["formatter", "source"] {
        let atom = vm.intern_atom(name);
        let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
        let value = vm
            .call_value(program, factory, Value::UNDEFINED, &[])
            .unwrap();
        inputs.push(value);
        owners.push(vm.core.heap.root(value));
    }
    (inputs, owners)
}

/// Checks a formatted list: its text and trace, and that its owner releases it.
fn assert_list_format_output(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    value: Value,
    method: &str,
    phase: &str,
) {
    let weak = vm.core.heap.weak_handle(value).unwrap();
    let owner = vm.core.heap.root(value);
    vm.collect_now(program);
    let atom = vm.intern_atom("inspect");
    let function = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let output = vm
        .call_value(program, function, Value::UNDEFINED, &[value])
        .unwrap();
    assert_eq!(
        vm.to_string(program, output).unwrap(),
        "A and B|iterator,factory,get-next,next,done,value,next,done,value,next,done",
        "{method}/{phase}"
    );
    vm.core.heap.release_root(owner);
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(weak).is_none());
}

/// The script of a segmenter over `input` at `granularity`, read through a `toString` that
/// collects.
fn segmenter_source(granularity: &str, input: &str) -> String {
    format!(
        r#"
            function formatter(){{return new Intl.Segmenter('en',{{granularity:'{granularity}'}});}}
            function input(){{return {{toString(){{$262.gc();return '{input}';}}}};}}
            function make(formatter){{return formatter.segment(input());}}
            "#
    )
}

#[test]
fn segmenter_cursors_own_source_and_release_derived_records() {
    let cases: &[(&str, &str, &[(&str, usize)])] = &[
        ("grapheme", "A😀B", &[("A", 0), ("😀", 1), ("B", 3)]),
        ("word", "hi there", &[("hi", 0), (" ", 2), ("there", 3)]),
        ("sentence", "Hi. Bye.", &[("Hi. ", 0), ("Bye.", 4)]),
    ];
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for &(granularity, input, expected) in cases {
            let source = segmenter_source(granularity, input);
            let program = compile(&source, "segmenter-source-ownership.js").unwrap();
            check_segmenter_cursor(&program, granularity, input, expected);
        }
    }
}

/// Takes the cursor of `formatter.segment(input())`, releasing the formatter and the Segments
/// wrapper, which the cursor alone must keep.
fn take_segment_cursor(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    granularity: &str,
) -> (
    Value,
    quench_runtime::RootId,
    [quench_runtime::heap::WeakHandle; 3],
) {
    let atom = vm.intern_atom("formatter");
    let function = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let formatter = vm
        .call_value(program, function, Value::UNDEFINED, &[])
        .unwrap();
    let formatter_weak = vm.core.heap.weak_handle(formatter).unwrap();
    let formatter_owner = vm.core.heap.root(formatter);
    let atom = vm.intern_atom("make");
    let function = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let segments = vm
        .call_value(program, function, Value::UNDEFINED, &[formatter])
        .unwrap();
    let segments_weak = vm.core.heap.weak_handle(segments).unwrap();
    let segments_owner = vm.core.heap.root(segments);
    let iterator = vm.get_iterator(program, segments).unwrap();
    let iterator_weak = vm.core.heap.weak_handle(iterator).unwrap();
    let iterator_owner = vm.core.heap.root(iterator);
    vm.core.heap.release_root(formatter_owner);
    vm.core.heap.release_root(segments_owner);
    vm.collect_now(program);
    assert_cursor_owns_formatter_only(&vm, granularity, formatter_weak, segments_weak);
    (
        iterator,
        iterator_owner,
        [formatter_weak, segments_weak, iterator_weak],
    )
}

/// After the Segments wrapper is released, the cursor keeps the formatter alive and the
/// wrapper dies.
fn assert_cursor_owns_formatter_only(
    vm: &Vm,
    granularity: &str,
    formatter_weak: quench_runtime::heap::WeakHandle,
    segments_weak: quench_runtime::heap::WeakHandle,
) {
    assert!(
        vm.core.heap.weak_value(formatter_weak).is_some(),
        "{granularity}: cursor must own formatter"
    );
    assert!(
        vm.core.heap.weak_value(segments_weak).is_none(),
        "{granularity}: cursor must release public Segments wrapper"
    );
}

/// Steps a segmenter cursor over `input` through `expected` and checks each record, then the
/// release of the cursor and its derived records.
fn check_segmenter_cursor(
    program: &quench_runtime::ResidualProgram,
    granularity: &str,
    input: &str,
    expected: &[(&str, usize)],
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let initial = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let (iterator, iterator_owner, [formatter_weak, segments_weak, iterator_weak]) =
        take_segment_cursor(&mut vm, program, granularity);
    let mut input_identity = None;
    for &record in expected {
        assert_segment_record(
            &mut vm,
            program,
            iterator,
            calls,
            record,
            input,
            &mut input_identity,
        );
    }
    assert!(vm.iterator_step_value(program, iterator).unwrap().is_none());
    assert!(vm.iterator_step_value(program, iterator).unwrap().is_none());
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(formatter_weak).is_some());
    assert!(vm.core.heap.weak_value(segments_weak).is_none());
    vm.core.heap.release_root(iterator_owner);
    vm.collect_now(program);
    for weak in [formatter_weak, segments_weak, iterator_weak] {
        assert!(vm.core.heap.weak_value(weak).is_none());
    }
    assert_eq!(vm.core.heap.root_count_for_test(), initial);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
}

/// Checks a segment record's `segment`, `index` and `input` fields, and returns its `input`.
fn assert_segment_fields(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    record: Value,
    (text, index): (&str, usize),
    input: &str,
) -> Value {
    let atom = vm.intern_atom("segment");
    let value = vm.own_property(record, atom).unwrap();
    assert_eq!(vm.to_string(program, value).unwrap(), text);
    let atom = vm.intern_atom("index");
    assert_eq!(
        vm.own_property(record, atom).unwrap(),
        Value::number(index as f64)
    );
    let atom = vm.intern_atom("input");
    let value = vm.own_property(record, atom).unwrap();
    assert_eq!(vm.to_string(program, value).unwrap(), input);
    value
}

/// Steps the cursor once and checks the record's text, index and input, which every record
/// shares by identity, and that the record is released by its owner.
fn assert_segment_record(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    iterator: Value,
    calls: usize,
    (text, index): (&str, usize),
    input: &str,
    input_identity: &mut Option<Value>,
) {
    let roots = vm.core.heap.root_count_for_test();
    let record = vm.iterator_step_value(program, iterator).unwrap().unwrap();
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    let weak = vm.core.heap.weak_handle(record).unwrap();
    let owner = vm.core.heap.root(record);
    vm.collect_now(program);
    let value = assert_segment_fields(vm, program, record, (text, index), input);
    if let Some(previous) = *input_identity {
        assert_eq!(previous, value);
    } else {
        *input_identity = Some(value);
    }
    vm.core.heap.release_root(owner);
    vm.collect_now(program);
    assert!(
        vm.core.heap.weak_value(weak).is_none(),
        "derived record must not be retained by its source"
    );
}

/// The script of a legacy `Intl.NumberFormat` view: `kind` selects the `format` getter or the
/// `resolvedOptions` method, which a collection in the wrapper's getter must keep alive.
fn number_format_legacy_source(kind: &str) -> String {
    format!(
        r#"
            var base=Object.create(Intl.NumberFormat.prototype);Intl.NumberFormat.call(base);
            var symbol=Object.getOwnPropertySymbols(base)[0];var last;
            function fresh(){{var value=new Intl.NumberFormat('en',{{style:'percent'}});Object.defineProperty(value,symbol,{{get(){{throw 'read actual fallback';}}}});return value;}}
            function wrapper(){{var object=Object.create(Intl.NumberFormat.prototype);Object.defineProperty(object,symbol,{{get(){{$262.gc();last=fresh();return last;}}}});return object;}}
            function method(){{return '{kind}'==='getter'?Object.getOwnPropertyDescriptor(Intl.NumberFormat.prototype,'format').get:Intl.NumberFormat.prototype.resolvedOptions;}}
            function input(){{return {{valueOf(){{$262.gc();return 1;}}}};}}
            "#
    )
}

#[test]
fn number_format_legacy_views_release_after_bound_or_options_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for kind in ["getter", "options"] {
            let source = number_format_legacy_source(kind);
            let program = compile(&source, "number-format-legacy-views.js").unwrap();
            check_number_format_legacy_view(&program, kind);
        }
    }
}

/// Runs the legacy view `kind` of `program`, and checks its roots, its formatter's lifetime
/// and the result.
fn check_number_format_legacy_view(program: &quench_runtime::ResidualProgram, kind: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let atom = vm.intern_atom("wrapper");
    let function = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let wrapper = vm
        .call_value(program, function, Value::UNDEFINED, &[])
        .unwrap();
    let wrapper_owner = vm.core.heap.root(wrapper);
    let atom = vm.intern_atom("method");
    let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let method = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.call_value(program, method, wrapper, &[]).unwrap();
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    let result_weak = vm.core.heap.weak_handle(result).unwrap();
    let owner = vm.core.heap.root(result);
    let atom = vm.intern_atom("last");
    let formatter = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let weak = vm.core.heap.weak_handle(formatter).unwrap();
    vm.set_property(vm.core.realm.globals, atom, Value::UNDEFINED)
        .unwrap();
    vm.collect_now(program);
    assert_eq!(vm.core.heap.weak_value(weak).is_some(), kind == "getter");
    assert_legacy_view_output(&mut vm, program, kind, result);
    vm.core.heap.release_root(owner);
    vm.core.heap.release_root(wrapper_owner);
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(weak).is_none());
    assert!(vm.core.heap.weak_value(result_weak).is_none());
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    assert_eq!(vm.core.heap.root_count_for_test(), roots - 1);
}

/// Reads the legacy view's result: the bound `format` applied to an input, or the resolved
/// `style` of the options object.
fn assert_legacy_view_output(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    kind: &str,
    result: Value,
) {
    if kind == "getter" {
        let atom = vm.intern_atom("input");
        let function = vm.own_property(vm.core.realm.globals, atom).unwrap();
        let input = vm
            .call_value(program, function, Value::UNDEFINED, &[])
            .unwrap();
        let output = vm
            .call_value(program, result, Value::UNDEFINED, &[input])
            .unwrap();
        assert_eq!(vm.to_string(program, output).unwrap(), "100%");
    } else {
        let atom = vm.intern_atom("style");
        let value = vm.own_property(result, atom).unwrap();
        assert_eq!(vm.to_string(program, value).unwrap(), "percent");
    }
}
