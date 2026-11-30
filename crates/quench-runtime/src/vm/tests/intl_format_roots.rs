//! VM regressions: intl format roots.

use super::*;

#[test]
fn list_format_roots_fresh_iterators_across_step_getters() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for method in ["format", "formatToParts"] {
            for phase in ["done", "value", "iterator", "factory", "get-next", "next"] {
                for abrupt in [false, true] {
                    let source = format!(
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
                    );
                    let program = compile(&source, "list-format-iterator-views.js").unwrap();
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    vm.execute(&program).unwrap();
                    let mut inputs = Vec::new();
                    let mut owners = Vec::new();
                    for name in ["formatter", "source"] {
                        let atom = vm.intern_atom(name);
                        let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                        let value = vm
                            .call_value(&program, factory, Value::UNDEFINED, &[])
                            .unwrap();
                        inputs.push(value);
                        owners.push(vm.heap.root(value));
                    }
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let atom = vm.intern_atom("invoke");
                    let function = vm.own_property(vm.realm.globals, atom).unwrap();
                    let result = vm.call_value(&program, function, Value::UNDEFINED, &inputs);
                    assert_eq!(result.is_ok(), !abrupt, "{method}/{phase}/{abrupt}");
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    match result {
                        Ok(value) => {
                            let weak = vm.heap.weak_handle(value).unwrap();
                            let owner = vm.heap.root(value);
                            vm.collect_now(&program);
                            let atom = vm.intern_atom("inspect");
                            let function = vm.own_property(vm.realm.globals, atom).unwrap();
                            let output = vm
                                .call_value(&program, function, Value::UNDEFINED, &[value])
                                .unwrap();
                            assert_eq!(
                                vm.to_string(&program, output).unwrap(),
                                "A and B|iterator,factory,get-next,next,done,value,next,done,value,next,done",
                                "{method}/{phase}"
                            );
                            vm.heap.release_root(owner);
                            vm.collect_now(&program);
                            assert!(vm.heap.weak_value(weak).is_none());
                        }
                        Err(error) => {
                            let atom = vm.intern_atom("kind");
                            let value = vm
                                .own_property(error.thrown_value().unwrap(), atom)
                                .unwrap();
                            assert_eq!(vm.to_string(&program, value).unwrap(), phase);
                        }
                    }
                    for owner in owners {
                        vm.heap.release_root(owner);
                    }
                    vm.collect_now(&program);
                }
            }
        }
    }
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
            let source = format!(
                r#"
            function formatter(){{return new Intl.Segmenter('en',{{granularity:'{granularity}'}});}}
            function input(){{return {{toString(){{$262.gc();return '{input}';}}}};}}
            function make(formatter){{return formatter.segment(input());}}
            "#
            );
            let program = compile(&source, "segmenter-source-ownership.js").unwrap();
            let mut vm = Vm::new(TestHost::default().with_test262());
            vm.execute(&program).unwrap();
            let initial = vm.heap.root_count_for_test();
            let calls = vm.active_call_roots.len();
            let atom = vm.intern_atom("formatter");
            let function = vm.own_property(vm.realm.globals, atom).unwrap();
            let formatter = vm
                .call_value(&program, function, Value::UNDEFINED, &[])
                .unwrap();
            let formatter_weak = vm.heap.weak_handle(formatter).unwrap();
            let formatter_owner = vm.heap.root(formatter);
            let atom = vm.intern_atom("make");
            let function = vm.own_property(vm.realm.globals, atom).unwrap();
            let segments = vm
                .call_value(&program, function, Value::UNDEFINED, &[formatter])
                .unwrap();
            let segments_weak = vm.heap.weak_handle(segments).unwrap();
            let segments_owner = vm.heap.root(segments);
            let iterator = vm.get_iterator(&program, segments).unwrap();
            let iterator_weak = vm.heap.weak_handle(iterator).unwrap();
            let iterator_owner = vm.heap.root(iterator);
            vm.heap.release_root(formatter_owner);
            vm.heap.release_root(segments_owner);
            vm.collect_now(&program);
            assert!(
                vm.heap.weak_value(formatter_weak).is_some(),
                "{granularity}: cursor must own formatter"
            );
            assert!(
                vm.heap.weak_value(segments_weak).is_none(),
                "{granularity}: cursor must release public Segments wrapper"
            );
            let mut input_identity = None;
            for &(text, index) in expected {
                let roots = vm.heap.root_count_for_test();
                let record = vm.iterator_step_value(&program, iterator).unwrap().unwrap();
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                let weak = vm.heap.weak_handle(record).unwrap();
                let owner = vm.heap.root(record);
                vm.collect_now(&program);
                let atom = vm.intern_atom("segment");
                let value = vm.own_property(record, atom).unwrap();
                assert_eq!(vm.to_string(&program, value).unwrap(), text);
                let atom = vm.intern_atom("index");
                assert_eq!(
                    vm.own_property(record, atom).unwrap(),
                    Value::number(index as f64)
                );
                let atom = vm.intern_atom("input");
                let value = vm.own_property(record, atom).unwrap();
                assert_eq!(vm.to_string(&program, value).unwrap(), input);
                if let Some(previous) = input_identity {
                    assert_eq!(previous, value);
                } else {
                    input_identity = Some(value);
                }
                vm.heap.release_root(owner);
                vm.collect_now(&program);
                assert!(
                    vm.heap.weak_value(weak).is_none(),
                    "derived record must not be retained by its source"
                );
            }
            assert!(
                vm.iterator_step_value(&program, iterator)
                    .unwrap()
                    .is_none()
            );
            assert!(
                vm.iterator_step_value(&program, iterator)
                    .unwrap()
                    .is_none()
            );
            vm.collect_now(&program);
            assert!(vm.heap.weak_value(formatter_weak).is_some());
            assert!(vm.heap.weak_value(segments_weak).is_none());
            vm.heap.release_root(iterator_owner);
            vm.collect_now(&program);
            for weak in [formatter_weak, segments_weak, iterator_weak] {
                assert!(vm.heap.weak_value(weak).is_none());
            }
            assert_eq!(vm.heap.root_count_for_test(), initial);
            assert_eq!(vm.active_call_roots.len(), calls);
        }
    }
}

#[test]
fn number_format_legacy_views_release_after_bound_or_options_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for kind in ["getter", "options"] {
            let source = format!(
                r#"
            var base=Object.create(Intl.NumberFormat.prototype);Intl.NumberFormat.call(base);
            var symbol=Object.getOwnPropertySymbols(base)[0];var last;
            function fresh(){{var value=new Intl.NumberFormat('en',{{style:'percent'}});Object.defineProperty(value,symbol,{{get(){{throw 'read actual fallback';}}}});return value;}}
            function wrapper(){{var object=Object.create(Intl.NumberFormat.prototype);Object.defineProperty(object,symbol,{{get(){{$262.gc();last=fresh();return last;}}}});return object;}}
            function method(){{return '{kind}'==='getter'?Object.getOwnPropertyDescriptor(Intl.NumberFormat.prototype,'format').get:Intl.NumberFormat.prototype.resolvedOptions;}}
            function input(){{return {{valueOf(){{$262.gc();return 1;}}}};}}
            "#
            );
            let program = compile(&source, "number-format-legacy-views.js").unwrap();
            let mut vm = Vm::new(TestHost::default().with_test262());
            vm.execute(&program).unwrap();
            let atom = vm.intern_atom("wrapper");
            let function = vm.own_property(vm.realm.globals, atom).unwrap();
            let wrapper = vm
                .call_value(&program, function, Value::UNDEFINED, &[])
                .unwrap();
            let wrapper_owner = vm.heap.root(wrapper);
            let atom = vm.intern_atom("method");
            let factory = vm.own_property(vm.realm.globals, atom).unwrap();
            let method = vm
                .call_value(&program, factory, Value::UNDEFINED, &[])
                .unwrap();
            let roots = vm.heap.root_count_for_test();
            let calls = vm.active_call_roots.len();
            let result = vm.call_value(&program, method, wrapper, &[]).unwrap();
            assert_eq!(vm.heap.root_count_for_test(), roots);
            assert_eq!(vm.active_call_roots.len(), calls);
            let result_weak = vm.heap.weak_handle(result).unwrap();
            let owner = vm.heap.root(result);
            let atom = vm.intern_atom("last");
            let formatter = vm.own_property(vm.realm.globals, atom).unwrap();
            let weak = vm.heap.weak_handle(formatter).unwrap();
            vm.set_property(vm.realm.globals, atom, Value::UNDEFINED)
                .unwrap();
            vm.collect_now(&program);
            assert_eq!(vm.heap.weak_value(weak).is_some(), kind == "getter");
            if kind == "getter" {
                let atom = vm.intern_atom("input");
                let function = vm.own_property(vm.realm.globals, atom).unwrap();
                let input = vm
                    .call_value(&program, function, Value::UNDEFINED, &[])
                    .unwrap();
                let output = vm
                    .call_value(&program, result, Value::UNDEFINED, &[input])
                    .unwrap();
                assert_eq!(vm.to_string(&program, output).unwrap(), "100%");
            } else {
                let atom = vm.intern_atom("style");
                let value = vm.own_property(result, atom).unwrap();
                assert_eq!(vm.to_string(&program, value).unwrap(), "percent");
            }
            vm.heap.release_root(owner);
            vm.heap.release_root(wrapper_owner);
            vm.collect_now(&program);
            assert!(vm.heap.weak_value(weak).is_none());
            assert!(vm.heap.weak_value(result_weak).is_none());
            assert_eq!(vm.active_call_roots.len(), calls);
            assert_eq!(vm.heap.root_count_for_test(), roots - 1);
        }
    }
}
