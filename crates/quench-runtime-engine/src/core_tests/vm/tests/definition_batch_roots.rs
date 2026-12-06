//! VM regressions: definition batch roots.

use super::*;

type Compile =
    fn(&str, &str) -> Result<quench_runtime::ResidualProgram, Vec<quench_runtime::Diagnostic>>;

#[test]
fn definition_batch_roots_release_after_each_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "own-keys-throw",
            "own-descriptor-throw",
            "get-descriptor-throw",
            "parse-throw",
            "invalid-late",
            "define-reject",
            "define-throw",
            "success",
        ] {
            assert_batch_definition_roots_release(compile, phase);
        }
    }
}

fn batch_definition_source(phase: &str) -> String {
    format!(
        r#"
                var weak, marker = {{kind:'{phase}'}};
                var backing = {{}};
                var target = new Proxy(backing, {{defineProperty(object,key,descriptor) {{
                    $262.gc();
                    if (key === 'second' && '{phase}' === 'define-reject') return false;
                    if (key === 'second' && '{phase}' === 'define-throw') throw marker;
                    return Reflect.defineProperty(object,key,descriptor);
                }}}});
                var descriptors = new Proxy({{
                    first: {{get value() {{var value = {{rank:42}}; weak = new WeakRef(value); $262.gc(); return value;}}}},
                    second: {{get value() {{$262.gc(); if ('{phase}' === 'parse-throw') throw marker; return 43;}}}}
                }}, {{
                    ownKeys() {{$262.gc(); if ('{phase}' === 'own-keys-throw') throw marker; return ['first','second'];}},
                    getOwnPropertyDescriptor(object,key) {{$262.gc();
                        if (key === 'second' && '{phase}' === 'own-descriptor-throw') throw marker;
                        return {{enumerable:true, configurable:true}};
                    }},
                    get(object,key) {{$262.gc();
                        if (key === 'second' && '{phase}' === 'get-descriptor-throw') throw marker;
                        if (key === 'second' && '{phase}' === 'invalid-late') return {{get:1}};
                        return Reflect.get(object,key);
                    }}
                }});
            "#
    )
}

fn assert_batch_definition_roots_release(compile: Compile, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = batch_definition_source(phase);
    let program = compile(&source, "definition-batch-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let values = ["target", "descriptors", "marker"].map(|name| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.core.realm.globals, atom).unwrap()
    });
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.object_define_properties(&program, &values[..2]);
    // End this direct host job before checking temporary-root cleanup.
    vm.clear_kept_objects();
    match phase {
        "success" => assert_eq!(result.unwrap(), values[0]),
        "invalid-late" | "define-reject" => {
            let error = result.unwrap_err();
            assert!(vm.format_error(&program, &error).contains("TypeError"));
        }
        _ => assert_eq!(result.unwrap_err().thrown_value(), Some(values[2])),
    }
    assert_eq!(vm.core.heap.root_count_for_test(), roots, "{phase}");
    assert_eq!(vm.call_stack.active_call_roots.len(), calls, "{phase}");
    let weak = vm.intern_atom("weak");
    let weak = vm.own_property(vm.core.realm.globals, weak).unwrap();
    let weak = match vm.core.heap.get(weak) {
        Some(super::super::Cell::WeakRef { target, .. }) => *target,
        _ => None,
    };
    vm.collect_now(&program);
    if phase != "own-keys-throw" {
        let weak = weak.expect("first descriptor created a weak value tracker");
        assert_eq!(
            vm.core.heap.weak_value(weak).is_some(),
            matches!(phase, "success" | "define-reject" | "define-throw"),
            "{phase}"
        );
    }
}

#[test]
fn definition_record_stack_exhaustion_preserves_root_scopes() {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let program = Engine::specialize("var target = {};", "definition-stack-budget.js").unwrap();
    vm.execute(&program).unwrap();
    let atom = vm.intern_atom("target");
    let target = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let key = vm.core.heap.alloc_string("entry".into());
    let record =
        super::super::object_descriptors::PropertyDescriptorRecord::data(Value::number(42.0));
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let mut guards = Vec::new();
    while let Ok(guard) = quench_stack::StackGuard::enter() {
        guards.push(guard);
    }
    let error = vm
        .define_own_property_record(&program, target, key, record)
        .unwrap_err();
    drop(guards);
    assert!(
        vm.format_error(&program, &error)
            .contains(quench_stack::STACK_EXHAUSTED_MESSAGE)
    );
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    assert!(
        vm.define_own_property_record(&program, target, key, record)
            .unwrap()
    );
}

#[test]
fn definition_record_roots_release_across_target_kinds() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "ordinary-ok",
            "ordinary-reject",
            "array-ok",
            "array-reject",
            "length-ok",
            "length-reject",
            "length-throw",
            "typed-ok",
            "typed-reject",
            "typed-throw",
            "proxy-ok",
            "proxy-reject",
            "proxy-throw",
            "proxy-invariant",
        ] {
            assert_definition_record_roots_release(compile, phase);
        }
    }
}

fn record_definition_source(phase: &str) -> String {
    format!(
        r#"
                var target={{}};
                if ('{phase}'.startsWith('array-') || '{phase}'.startsWith('length-')) target=[];
                if ('{phase}'.startsWith('typed-')) target=new Uint8Array('{phase}' === 'typed-reject' ? 0 : 1);
                if ('{phase}' === 'ordinary-reject' || '{phase}' === 'array-reject' || '{phase}' === 'length-reject') Object.freeze(target);
                if ('{phase}'.startsWith('proxy-')) target=new Proxy(target, {{get defineProperty() {{$262.gc();
                    return function(target,key,descriptor) {{$262.gc(); if ('{phase}' === 'proxy-throw') throw {{kind:'{phase}'}}; return '{phase}' !== 'proxy-reject';}};
                }}}});
                var key='{phase}'.startsWith('length-') ? 'length' : '{phase}'.startsWith('array-') || '{phase}'.startsWith('typed-') ? '0' : 'entry';
                var descriptor={{get value() {{$262.gc(); return {{rank:42, valueOf() {{$262.gc();
                    if ('{phase}' === 'length-throw' || '{phase}' === 'typed-throw') throw {{kind:'{phase}'}}; return 2;
                }}}};}}, writable:true, enumerable:!'{phase}'.startsWith('length-'), configurable:!'{phase}'.startsWith('length-') && '{phase}' !== 'proxy-invariant'}};
            "#
    )
}

fn assert_definition_record_roots_release(compile: Compile, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = record_definition_source(phase);
    let program = compile(&source, "definition-record-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let values = ["target", "key", "descriptor"].map(|name| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.core.realm.globals, atom).unwrap()
    });
    let record = vm.to_property_descriptor(&program, values[2]).unwrap();
    let weak = vm.core.heap.weak_handle(record.value.unwrap()).unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.define_own_property_record(&program, values[0], values[1], record);
    if phase.ends_with("-throw") || phase == "proxy-invariant" {
        let error = result.unwrap_err();
        if phase == "proxy-invariant" {
            assert!(vm.format_error(&program, &error).contains("TypeError"));
        } else {
            let atom = vm.intern_atom("kind");
            let kind = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
        }
    } else {
        assert_eq!(result.unwrap(), phase.ends_with("-ok"), "{phase}");
    }
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    vm.collect_now(&program);
    assert_eq!(
        vm.core.heap.weak_value(weak).is_some(),
        matches!(phase, "ordinary-ok" | "array-ok"),
        "{phase}"
    );
}

#[test]
fn reflect_definition_roots_release_after_callback_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "success",
            "proxy-success",
            "proxy-forward",
            "proxy-revoke-during-getter",
            "proxy-false",
            "proxy-getter-throw",
            "proxy-call-throw",
            "proxy-revoked",
            "descriptor-throw",
            "key-throw",
            "primitive-target",
            "invalid-get",
            "mixed",
        ] {
            assert_reflect_definition_roots_release(compile, phase);
        }
    }
}

fn reflect_definition_source(phase: &str) -> String {
    format!(
        r#"
                var target = '{phase}' === 'primitive-target' ? 1 : {{}};
                if ('{phase}' === 'proxy-revoke-during-getter') {{
                    var revocable = Proxy.revocable(target, {{get defineProperty() {{
                        revocable.revoke(); $262.gc(); return function(target, key, descriptor) {{$262.gc(); return true;}};
                    }}}}); target = revocable.proxy;
                }} else if ('{phase}'.startsWith('proxy-')) {{
                    if ('{phase}' === 'proxy-revoked') {{var revocable = Proxy.revocable(target, {{}}); target = revocable.proxy; revocable.revoke();}}
                    else target = new Proxy(target, {{get defineProperty() {{$262.gc();
                        if ('{phase}' === 'proxy-forward') return undefined;
                        if ('{phase}' === 'proxy-getter-throw') throw {{kind:'{phase}'}};
                        return function(target, key, descriptor) {{$262.gc();
                            if ('{phase}' === 'proxy-call-throw') throw {{kind:'{phase}'}};
                            return '{phase}' !== 'proxy-false';
                        }};
                    }}}});
                }}
                var key = {{[Symbol.toPrimitive]() {{$262.gc(); if ('{phase}' === 'key-throw') throw {{kind:'{phase}'}}; return Symbol('entry');}}}};
                var descriptor = {{get value() {{$262.gc(); if ('{phase}' === 'descriptor-throw') throw {{kind:'{phase}'}}; return {{rank:42}};}},
                    get writable() {{$262.gc(); return true;}}, configurable:true}};
                if ('{phase}' === 'invalid-get' || '{phase}' === 'mixed')
                    Object.defineProperty(descriptor, 'get', {{get() {{$262.gc(); return '{phase}' === 'invalid-get' ? 1 : undefined;}}}});
            "#
    )
}

fn assert_reflect_definition_roots_release(compile: Compile, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = reflect_definition_source(phase);
    let program = compile(&source, "reflect-definition-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let args = ["target", "key", "descriptor"].map(|name| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.core.realm.globals, atom).unwrap()
    });
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.reflect_define_property(&program, &args);
    let succeeds = matches!(
        phase,
        "success"
            | "proxy-success"
            | "proxy-false"
            | "proxy-forward"
            | "proxy-revoke-during-getter"
    );
    assert_eq!(result.is_ok(), succeeds, "{phase}");

    if let Err(error) = &result {
        if phase.ends_with("-throw") {
            let thrown = error.thrown_value().unwrap();
            let atom = vm.intern_atom("kind");
            let kind = vm.own_property(thrown, atom).unwrap();
            assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
        } else {
            assert!(vm.format_error(&program, error).contains("TypeError"));
        }
    }
    if succeeds {
        assert_eq!(result.unwrap(), Vm::integrity_bool(phase != "proxy-false"));
    }
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
}

fn define_property_record_source() -> &'static str {
    let source = r#"
      const marker = {};
      function readThroughGetter(value) {
        const record = {
          get value() {
            if ((value & 63) === 0) $262.gc();
            if (value === 5050) throw marker;
            return value;
          }
        };
        return record.value;
      }
      let total = 0;
      let caught = false;
      for (let value = 0; value < 6000; value++) {
        try { total += readThroughGetter(value); }
        catch (error) { caught = error === marker; }
      }
      print(total + " " + caught);
    "#;
    source
}

#[test]
fn lane_define_property_record_matches_interpreter_across_gc_and_throw() {
    let source = define_property_record_source();
    let program = Engine::specialize(source, "lane-define-property-record.js").unwrap();

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()).with_test262())
        .execute(&program)
        .unwrap();

    let compiled_output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()).with_test262());
    compiled.set_memory_policy(quench_runtime::MemoryPolicy::Throughput);
    compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    compiled.execute(&program).unwrap();

    assert_eq!(
        compiled_output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );
    assert_eq!(compiled_output.borrow().as_slice(), ["17991950 true"]);
}

#[test]
fn define_property_keeps_its_values_through_collections_its_conversions_run() {
    let source = r#"
      const churn = () => { let keep = []; for (let i = 0; i < 8000; i++) keep.push({ i, s: 'x' + i }); return keep.length; };
      const results = [];
      for (let round = 0; round < 6; round++) {
        const key = { toString() { churn(); return 'k' + round; } };
        const descriptor = {
          get enumerable() { churn(); return true; },
          get get() { churn(); const marker = { round }; return () => marker.round; },
        };
        const target = Object.defineProperty({}, key, descriptor);
        results.push(target['k' + round]);
        if (!Object.getOwnPropertyDescriptor(target, 'k' + round).enumerable) throw Error('enumerable lost');
        const reflected = {};
        if (!Reflect.defineProperty(reflected, key, { get value() { churn(); return [round]; }, writable: true })) throw Error('reflect');
        if (reflected['k' + round][0] !== round) throw Error('value lost');
      }
      if (results.join() !== Array.from({ length: 6 }, (_, i) => i).join()) throw Error('getter results ' + results);
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "define-roots.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "define-roots.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}
