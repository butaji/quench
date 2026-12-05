//! VM regressions: string match roots.

use super::*;

/// The receiver and pattern of one native call, with the roots and weak handles it must keep.
struct CallInputs {
    values: [Value; 2],
    handles: [quench_runtime::heap::WeakHandle; 2],
    roots: usize,
    calls: usize,
}

impl CallInputs {
    /// Builds the receiver, then the pattern while the receiver is rooted.
    fn new(
        vm: &mut Vm,
        program: &quench_runtime::ResidualProgram,
        pattern: impl FnOnce(&mut Vm) -> Value,
    ) -> Self {
        let receiver = call_global(vm, program, "receiver");
        let root = vm.heap.root(receiver);
        let pattern = pattern(vm);
        vm.heap.release_root(root);
        let values = [receiver, pattern];
        Self {
            values,
            handles: values.map(|value| vm.heap.weak_handle(value).unwrap()),
            roots: vm.heap.root_count_for_test(),
            calls: vm.active_call_roots.len(),
        }
    }

    /// A native call leaves the roots and the weak handles of its inputs as it found them.
    fn assert_kept(&self, vm: &Vm) {
        assert_eq!(vm.heap.root_count_for_test(), self.roots);
        assert_eq!(vm.active_call_roots.len(), self.calls);
        for (handle, value) in self.handles.iter().zip(self.values) {
            assert_eq!(vm.heap.weak_value(*handle), Some(value));
        }
    }
}

/// Calls the global function `name` of the program with no arguments.
fn call_global(vm: &mut Vm, program: &quench_runtime::ResidualProgram, name: &str) -> Value {
    let function = global_function(vm, name);
    vm.call_value(program, function, Value::UNDEFINED, &[])
        .unwrap()
}

fn global_function(vm: &mut Vm, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    vm.own_property(vm.realm.globals, atom).unwrap()
}

/// Checks that a custom dispatch result still holds its `argument` and `receiver` after a collection.
fn assert_echoed_inputs(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    value: Value,
    inputs: [Value; 2],
) {
    let owner = vm.heap.root(value);
    vm.collect_now(program);
    for (key, expected) in [("argument", inputs[0]), ("receiver", inputs[1])] {
        let atom = vm.intern_atom(key);
        assert_eq!(vm.own_property(value, atom), Some(expected));
    }
    vm.heap.release_root(owner);
}

/// Checks a fallback result after a collection: the intrinsic matcher over the converted input.
/// Returns the matcher for further checks.
fn assert_fallback_result(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    value: Value,
) -> Value {
    let owner = vm.heap.root(value);
    vm.collect_now(program);
    let atom = vm.intern_atom("matcher");
    let matcher = vm.own_property(value, atom).unwrap();
    assert!(
        matches!(vm.heap.get(matcher),Some(super::super::Cell::RegExp{meta,..})if meta.source.host_string()=="a")
    );
    let atom = vm.intern_atom("input");
    let input = vm.own_property(value, atom).unwrap();
    assert!(
        vm.heap
            .string(input)
            .is_some_and(|text| text.units() == [0xd800, 97])
    );
    vm.heap.release_root(owner);
    matcher
}

/// Checks that a thrown error carries the `kind` of the phase that threw it.
fn assert_thrown_kind(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    thrown: Value,
    phase: &str,
) {
    let atom = vm.intern_atom("kind");
    let value = vm.own_property(thrown, atom).unwrap();
    assert_eq!(vm.to_string(program, value).unwrap(), phase);
}

/// After a collection, the weak handles of the released inputs are dead.
fn assert_collected(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    handles: impl IntoIterator<Item = quench_runtime::heap::WeakHandle>,
) {
    vm.collect_now(program);
    for handle in handles {
        assert!(vm.heap.weak_value(handle).is_none());
    }
}

#[test]
fn string_match_search_custom_dispatch_roots_original_inputs() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (native, name) in [
            (super::super::Native::StringMatch, "match"),
            (super::super::Native::StringSearch, "search"),
        ] {
            for phase in ["get", "call"] {
                for abrupt in [false, true] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = search_custom_dispatch_source(name, phase, abrupt);
                    let program = compile(&source, "string-custom-dispatch-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let inputs = CallInputs::new(&mut vm, &program, |vm| {
                        call_global(vm, &program, "pattern")
                    });
                    let [receiver, pattern] = inputs.values;
                    let outcome =
                        vm.string_match_or_search_native(&program, native, receiver, &[pattern]);
                    assert_eq!(outcome.is_ok(), !abrupt, "{name}/{phase}/{abrupt}");
                    inputs.assert_kept(&vm);
                    match outcome {
                        Ok(value) => assert_echoed_inputs(&mut vm, &program, value, inputs.values),
                        Err(error) => assert_thrown_kind(
                            &mut vm,
                            &program,
                            error.thrown_value().unwrap(),
                            phase,
                        ),
                    }
                    assert_collected(&mut vm, &program, inputs.handles);
                }
            }
        }
    }
}

fn search_custom_dispatch_source(name: &str, phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                        function hit(name) {{if(name==='{phase}') {{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                        function selected() {{return function(arg) {{hit('call');if(this.tag!==43||arg.tag!==42)throw {{kind:'identity'}};return {{tag:44,argument:arg,receiver:this}};}};}}
                        function receiver() {{return {{tag:42,[Symbol.toPrimitive]() {{throw {{kind:'coerced'}};}}}};}}
                        function pattern() {{return {{tag:43,get [Symbol.{name}]() {{hit('get');return selected();}}}};}}
                    "#
    )
}

#[test]
fn string_match_search_fallback_roots_converted_input_and_fresh_matcher() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (native, name) in [
            (super::super::Native::StringMatch, "match"),
            (super::super::Native::StringSearch, "search"),
        ] {
            for phase in ["input", "pattern", "method", "call"] {
                for abrupt in [false, true] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = search_fallback_source(name, phase, abrupt);
                    let program = compile(&source, "string-fallback-dispatch-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let inputs = CallInputs::new(&mut vm, &program, |vm| {
                        call_global(vm, &program, "pattern")
                    });
                    let [receiver, pattern] = inputs.values;
                    let outcome =
                        vm.string_match_or_search_native(&program, native, receiver, &[pattern]);
                    assert_eq!(outcome.is_ok(), !abrupt, "{name}/{phase}/{abrupt}");
                    inputs.assert_kept(&vm);
                    match outcome {
                        Ok(value) => {
                            assert_fallback_result(&mut vm, &program, value);
                        }
                        Err(error) => assert_thrown_kind(
                            &mut vm,
                            &program,
                            error.thrown_value().unwrap(),
                            phase,
                        ),
                    }
                    assert_collected(&mut vm, &program, inputs.handles);
                }
            }
        }
    }
}

fn search_fallback_source(name: &str, phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                        function hit(name) {{if(name==='{phase}') {{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                        function selected() {{return function(input) {{hit('call');if(input.charCodeAt(0)!==55296||this.source!=='a')throw {{kind:'values'}};return {{tag:44,matcher:this,input:input}};}};}}
                        Object.defineProperty(RegExp.prototype,Symbol.{name},{{configurable:true,get() {{hit('method');return selected();}}}});
                        function receiver() {{return {{[Symbol.toPrimitive](hint) {{hit('input');if(hint!=='string')throw {{kind:'input-hint'}};return String.fromCharCode(55296,97);}}}};}}
                        function pattern() {{return {{[Symbol.{name}]:null,[Symbol.toPrimitive](hint) {{hit('pattern');if(hint!=='string')throw {{kind:'pattern-hint'}};return 'a';}}}};}}
                    "#
    )
}

#[test]
fn string_match_all_custom_dispatch_roots_flags_and_original_receiver() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in ["is-regexp", "flags", "flags-string", "method", "call"] {
            for abrupt in [false, true] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = all_custom_dispatch_source(phase, abrupt);
                let program = compile(&source, "string-match-all-custom-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let inputs =
                    CallInputs::new(&mut vm, &program, |vm| call_global(vm, &program, "pattern"));
                let [receiver, pattern] = inputs.values;
                let outcome = vm.string_match_all_native(&program, receiver, &[pattern]);
                assert_eq!(outcome.is_ok(), !abrupt, "{phase}/{abrupt}");
                inputs.assert_kept(&vm);
                match outcome {
                    Ok(value) => assert_echoed_inputs(&mut vm, &program, value, inputs.values),
                    Err(error) => {
                        assert_thrown_kind(&mut vm, &program, error.thrown_value().unwrap(), phase)
                    }
                }
                assert_collected(&mut vm, &program, inputs.handles);
            }
        }
    }
}

fn all_custom_dispatch_source(phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                    function hit(name) {{if(name==='{phase}') {{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function selected() {{return function(arg) {{hit('call');if(this.tag!==43||arg.tag!==42)throw {{kind:'identity'}};return {{tag:44,argument:arg,receiver:this}};}};}}
                    function receiver() {{return {{tag:42,[Symbol.toPrimitive]() {{throw {{kind:'coerced'}};}}}};}}
                    function pattern() {{return {{tag:43,
                        get [Symbol.match]() {{hit('is-regexp');return true;}},
                        get flags() {{hit('flags');return {{[Symbol.toPrimitive](hint) {{hit('flags-string');if(hint!=='string')throw {{kind:'flags-hint'}};return 'g';}}}};}},
                        get [Symbol.matchAll]() {{hit('method');return selected();}}
                    }};}}
                "#
    )
}

#[test]
fn string_match_all_fallback_roots_input_and_intrinsic_matcher() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (kind, phases) in [
            ("object", &["input", "pattern", "method", "call"][..]),
            ("primitive", &["input", "method", "call"][..]),
        ] {
            for phase in phases {
                for abrupt in [false, true] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = all_fallback_source(phase, abrupt);
                    let program = compile(&source, "string-match-all-fallback-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let inputs =
                        CallInputs::new(&mut vm, &program, |vm| pattern_value(vm, &program, kind));
                    let [receiver, pattern] = inputs.values;
                    let outcome = vm.string_match_all_native(&program, receiver, &[pattern]);
                    assert_eq!(outcome.is_ok(), !abrupt, "{kind}/{phase}/{abrupt}");
                    inputs.assert_kept(&vm);
                    match outcome {
                        Ok(value) => {
                            let matcher = assert_fallback_result(&mut vm, &program, value);
                            assert!(
                                matches!(vm.heap.get(matcher), Some(super::super::Cell::RegExp{meta,..}) if meta.flags.text()=="g")
                            );
                        }
                        Err(error) => assert_thrown_kind(
                            &mut vm,
                            &program,
                            error.thrown_value().unwrap(),
                            *phase,
                        ),
                    }
                    // A primitive pattern is the one-unit string `'a'`, the heap's shared string
                    // for its unit (`Heap::ascii_unit_strings`), which the program's own `'a'`
                    // keeps: strings have no identity, so only the receiver must die.
                    let released = if kind == "object" { 2 } else { 1 };
                    assert_collected(&mut vm, &program, inputs.handles.into_iter().take(released));
                }
            }
        }
    }
}

fn all_fallback_source(phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                        function hit(name) {{if(name==='{phase}') {{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                        function selected() {{return function(input) {{hit('call');if(input.charCodeAt(0)!==55296||this.source!=='a'||this.flags!=='g')throw {{kind:'values'}};return {{tag:44,matcher:this,input:input}};}};}}
                        Object.defineProperty(RegExp.prototype,Symbol.matchAll,{{configurable:true,get() {{hit('method');return selected();}}}});
                        function receiver() {{return {{[Symbol.toPrimitive](hint) {{hit('input');if(hint!=='string')throw {{kind:'input-hint'}};return String.fromCharCode(55296,97);}}}};}}
                        function pattern() {{return {{[Symbol.match]:false,[Symbol.matchAll]:null,[Symbol.toPrimitive](hint) {{hit('pattern');if(hint!=='string')throw {{kind:'pattern-hint'}};return 'a';}}}};}}
                    "#
    )
}

/// The pattern of a matchAll fallback: an object built by the program, or the one-unit string `a`.
fn pattern_value(vm: &mut Vm, program: &quench_runtime::ResidualProgram, kind: &str) -> Value {
    if kind == "object" {
        call_global_factory(vm, program, "pattern")
    } else {
        vm.heap.alloc_string("a".into())
    }
}
