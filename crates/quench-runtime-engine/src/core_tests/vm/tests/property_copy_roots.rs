//! VM regressions: property copy roots.

use super::*;

#[test]
fn property_copy_roots_release_after_callback_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for create in [false, true] {
            for phase in [
                "success",
                "keys",
                "descriptor",
                "get",
                "write",
                "reject",
                "excluded",
            ] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = format!(
                    r#"
                    function operands() {{
                        var source=new Proxy({{first:1,later:2}}, {{
                            ownKeys(object) {{$262.gc(); if ('{phase}'==='keys') throw {{kind:'keys'}};return Reflect.ownKeys(object);}},
                            getOwnPropertyDescriptor(object,key) {{$262.gc();if (('{phase}'==='descriptor' && key==='later') || ('{phase}'==='excluded' && key==='first')) throw {{kind:'descriptor'}};return Reflect.getOwnPropertyDescriptor(object,key);}},
                            get(object,key) {{$262.gc();if ('{phase}'==='get' && key==='later') throw {{kind:'get'}};return {{rank:key==='first'?42:43}};}}
                        }});
                        var target=new Proxy({{}}, {{
                            set(object,key,value) {{$262.gc();if ('{phase}'==='write' && key==='later') throw {{kind:'write'}};if ('{phase}'==='reject' && key==='later') return false;return Reflect.set(object,key,value);}},
                            defineProperty(object,key,descriptor) {{$262.gc();if ('{phase}'==='write' && key==='later') throw {{kind:'write'}};if ('{phase}'==='reject' && key==='later') return false;return Reflect.defineProperty(object,key,descriptor);}}
                        }});
                        return [target,source];
                    }}
                "#
                );
                let program = compile(&source, "copy-root-scope.js").unwrap();
                vm.execute(&program).unwrap();
                let atom = vm.intern_atom("operands");
                let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                let operands = vm
                    .call_value(&program, factory, Value::UNDEFINED, &[])
                    .unwrap();
                let args = vm
                    .heap
                    .array_elements(operands)
                    .map(|elements| elements.to_vec())
                    .expect("operands");
                let handles = args
                    .iter()
                    .map(|v| vm.heap.weak_handle(*v).unwrap())
                    .collect::<Vec<_>>();
                let excluded = if phase == "excluded" {
                    vec![vm.heap.alloc_string("first".into())]
                } else {
                    vec![]
                };
                let first_atom = vm.intern_atom("first");
                let later_atom = vm.intern_atom("later");
                let rank_atom = vm.intern_atom("rank");
                let excluded_handles = excluded
                    .iter()
                    .map(|value| vm.heap.weak_handle(*value).unwrap())
                    .collect::<Vec<_>>();
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let kind = if create {
                    super::super::object_symbols::PropertyCopyKind::CreateDataProperty
                } else {
                    super::super::object_symbols::PropertyCopyKind::Set
                };
                let result =
                    vm.copy_enumerable_properties(&program, args[0], args[1], &excluded, kind);
                assert_eq!(
                    result.is_ok(),
                    matches!(phase, "success" | "excluded"),
                    "create={create} {phase}"
                );
                if let Err(error) = &result {
                    if phase == "reject" {
                        assert!(vm.format_error(&program, error).contains("TypeError"));
                    } else {
                        let atom = vm.intern_atom("kind");
                        let kind = vm
                            .own_property(error.thrown_value().unwrap(), atom)
                            .unwrap();
                        assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
                    }
                }
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                if phase != "keys" && phase != "excluded" {
                    let value = vm.get_property(&program, args[0], first_atom).unwrap();
                    let rank = vm.get_property(&program, value, rank_atom).unwrap();
                    assert_eq!(rank, Value::number(42.0));
                }
                if phase == "success" || phase == "excluded" {
                    let value = vm.get_property(&program, args[0], later_atom).unwrap();
                    assert_eq!(
                        vm.get_property(&program, value, rank_atom).unwrap(),
                        Value::number(43.0)
                    );
                }
                vm.collect_now(&program);
                for handle in handles.into_iter().chain(excluded_handles) {
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}

#[test]
fn descriptor_snapshot_and_assign_root_fresh_native_arguments() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for descriptors in [false, true] {
            for fails in [false, true] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = format!(
                    r#"
                    function operands() {{return [1,new Proxy({{first:1,later:2}},{{
                        getOwnPropertyDescriptor(object,key) {{$262.gc();if ({fails} && key==='later') throw {{kind:'later'}};return {{value:{{rank:key==='first'?42:43}},writable:true,enumerable:true,configurable:true}};}},
                        get(object,key) {{$262.gc();if ({fails} && key==='later') throw {{kind:'later'}};return {{rank:key==='first'?42:43}};}}
                    }}),{{late:47}}];}}
                "#
                );
                let program = compile(&source, "snapshot-native-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let atom = vm.intern_atom("operands");
                let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                let operands = vm
                    .call_value(&program, factory, Value::UNDEFINED, &[])
                    .unwrap();
                let args = vm
                    .heap
                    .array_elements(operands)
                    .map(|elements| elements.to_vec())
                    .expect("operands");
                let source_handle = vm.heap.weak_handle(args[1]).unwrap();
                let later_handle = vm.heap.weak_handle(args[2]).unwrap();
                let first_atom = vm.intern_atom("first");
                let rank_atom = vm.intern_atom("rank");
                let value_atom = vm.intern_atom("value");
                let late_atom = vm.intern_atom("late");
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let result = if descriptors {
                    vm.object_get_own_property_descriptors(&program, &args[1..2])
                } else {
                    vm.object_assign(&program, &args)
                };
                assert_eq!(result.is_err(), fails);
                if let Err(error) = &result {
                    let atom = vm.intern_atom("kind");
                    let kind = vm
                        .own_property(error.thrown_value().unwrap(), atom)
                        .unwrap();
                    assert_eq!(vm.to_string(&program, kind).unwrap(), "later");
                }
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                let result_handle = if let Ok(result) = result {
                    let first = vm.get_property(&program, result, first_atom).unwrap();
                    let first = if descriptors {
                        vm.get_property(&program, first, value_atom).unwrap()
                    } else {
                        first
                    };
                    assert_eq!(
                        vm.get_property(&program, first, rank_atom).unwrap(),
                        Value::number(42.0)
                    );
                    if !descriptors {
                        assert_eq!(
                            vm.get_property(&program, result, late_atom).unwrap(),
                            Value::number(47.0)
                        );
                    }
                    Some(vm.heap.weak_handle(result).unwrap())
                } else {
                    None
                };
                vm.collect_now(&program);
                assert!(vm.heap.weak_value(source_handle).is_none());
                assert!(vm.heap.weak_value(later_handle).is_none());
                if let Some(handle) = result_handle {
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}

#[test]
fn object_assign_sees_prototype_setters_added_after_a_memoized_copy() {
    let source = r#"
      const check = (actual, expected, label) => { if (actual !== expected) throw Error(label + ': ' + actual); };
      const proto = {};
      const src = { a: 1, b: 2 };
      for (let i = 0; i < 4; i++) check(Object.assign(Object.create(proto), src).a, 1, 'primed');
      let hits = 0;
      Object.defineProperty(proto, 'a', { set(value) { hits += value; }, configurable: true });
      const target = Object.assign(Object.create(proto), src);
      check(hits, 1, 'setter called');
      check(Object.prototype.hasOwnProperty.call(target, 'a'), false, 'setter kept the key off the target');
      check(target.b, 2, 'other key copied');
      delete proto.a;
      Object.defineProperty(proto, 'b', { value: 0, writable: false, configurable: true });
      let threw = false;
      try { Object.assign(Object.create(proto), src); } catch (error) { threw = error instanceof TypeError; }
      check(threw, true, 'read-only inherited key throws');
      delete proto.b;
      check(Object.assign(Object.create(proto), src).b, 2, 'plain again');
      Object.defineProperty(Object.prototype, 'a', { set(value) { hits += 10 * value; }, configurable: true });
      Object.assign({}, src);
      check(hits, 11, 'Object.prototype setter');
      delete Object.prototype.a;
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "assign-memo.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "assign-memo.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

/// The `source` text of `object_templates_copy_constructions_until_a_read_of_them_changes`.
const OBJECT_TEMPLATES_COPY_CONSTRUCTIONS_UNTIL_A_READ_OF_THEM_CHANGES_SOURCE: &str = r#"
      var kState = Symbol('state');
      function State() { this.buffer = []; this.length = 0; this[kState] = 1.5; }
      State.prototype.flag = 0;
      function Message() { this.state = new State(); this.events = { __proto__: null }; this.url = ''; this.flag = State.prototype.flag; }
      function make() { return new Message(); }
      function makeAt(url, socket) { var m = new Message(); m.url = url; m.socket = socket; return m; }
      function probes() { return [State.prototype, 'flag']; }
      function parameters() { return ['url', 'socket']; }
      function atCheck(copy, url, socket) { return same(copy, makeAt(url, socket)) && copy.url === url && copy.socket === socket; }
      function describe(m) {
        return JSON.stringify([Reflect.ownKeys(m).map(String), Object.getPrototypeOf(m) === Message.prototype,
          Reflect.ownKeys(m.state).map(String), Object.getPrototypeOf(m.state) === State.prototype, m.state[kState],
          Object.getPrototypeOf(m.events), Array.isArray(m.state.buffer), m.flag]);
      }
      function same(a, b) { return describe(a) === describe(b); }
      // Two copies equal to a construction, sharing none of the objects it makes anew.
      function check(first, second, constructed) { return same(first, constructed) && same(second, constructed) && distinct(first, second); }
      function distinct(a, b) { return a !== b && a.state !== b.state && a.state.buffer !== b.state.buffer && a.events !== b.events; }
      function setFlag(value) { State.prototype.flag = value; }
      function addKey() { Message.prototype.extra = 1; }
      function churn() { for (var k = 0; k < 20000; k++) { var o = {}; o['junk' + k] = k; } }
    "#;

#[test]
fn object_templates_copy_constructions_until_a_read_of_them_changes() {
    let source = OBJECT_TEMPLATES_COPY_CONSTRUCTIONS_UNTIL_A_READ_OF_THEM_CHANGES_SOURCE;
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize(source, "object-templates.js").unwrap();
    vm.execute(&program).unwrap();
    let call = |vm: &mut Vm, name: &str, args: &[Value]| {
        let atom = vm.intern_atom(name);
        let function = vm.own_property(vm.realm.globals, atom).unwrap();
        vm.call_value(&program, function, Value::UNDEFINED, args)
            .unwrap()
    };
    let capture = |vm: &mut Vm| {
        let (template, witness) = (call(vm, "make", &[]), call(vm, "make", &[]));
        let probes = call(vm, "probes", &[]);
        let pair = vm.heap.array_elements(probes).unwrap().as_slice().to_vec();
        vm.capture_object_template(template, witness, &[(pair[0], pair[1])], &[])
            .unwrap()
    };
    let id = capture(&mut vm);
    // Values this test holds are unrooted: each check takes them in one call made once they
    // exist, before anything else allocates.
    let check = |vm: &mut Vm, id| {
        let constructed = call(vm, "make", &[]);
        let (first, second) = (
            vm.instantiate_object_template(id, &[]).unwrap(),
            vm.instantiate_object_template(id, &[]).unwrap(),
        );
        assert_eq!(
            call(vm, "check", &[first, second, constructed]),
            Value::TRUE
        );
    };
    check(&mut vm, id);

    // Shape compaction renumbers the guarded shapes; the template follows.
    call(&mut vm, "churn", &[]);
    collect_compacting_shapes(&mut vm, &program);
    check(&mut vm, id);

    // A probed value and a guarded layout each retire the template.
    call(&mut vm, "setFlag", &[Value::number(2.0)]);
    assert!(vm.instantiate_object_template(id, &[]).is_none());
    let id = capture(&mut vm);
    assert!(vm.instantiate_object_template(id, &[]).is_some());

    // Parameters: constructions that differ there, copies that take the caller's values.
    let (a, b) = (Value::number(1.0), Value::number(2.0));
    let (template, witness) = (
        call(&mut vm, "makeAt", &[a, Value::TRUE]),
        call(&mut vm, "makeAt", &[b, Value::FALSE]),
    );
    let probes = call(&mut vm, "probes", &[]);
    let pair = vm.heap.array_elements(probes).unwrap().as_slice().to_vec();
    let keys = call(&mut vm, "parameters", &[]);
    let keys = vm.heap.array_elements(keys).unwrap().as_slice().to_vec();
    assert_differing_templates_need_parameters(&mut vm, template, witness, &pair);
    let parameterized = vm
        .capture_object_template(template, witness, &[(pair[0], pair[1])], &keys)
        .unwrap();
    let c = Value::number(3.0);
    let copy = vm
        .instantiate_object_template(parameterized, &[c, Value::NULL])
        .unwrap();
    assert_eq!(
        call(&mut vm, "atCheck", &[copy, c, Value::NULL]),
        Value::TRUE
    );
    assert_one_argument_per_parameter(&mut vm, parameterized, c);

    call(&mut vm, "addKey", &[]);
    assert!(vm.instantiate_object_template(id, &[]).is_none());
    assert!(
        vm.instantiate_object_template(parameterized, &[c, Value::NULL])
            .is_none()
    );
}

fn collect_compacting_shapes(vm: &mut Vm, program: &quench_runtime::ResidualProgram) {
    let shapes = vm.shapes.len();
    vm.collect_now(&program);
    assert!(
        vm.shapes.len() < shapes,
        "the collection compacted the shape table"
    );
}

fn assert_differing_templates_need_parameters(
    vm: &mut Vm,
    template: Value,
    witness: Value,
    pair: &[Value],
) {
    assert!(
        vm.capture_object_template(template, witness, &[(pair[0], pair[1])], &[])
            .is_none(),
        "differing primitives need parameters"
    );
}

fn assert_one_argument_per_parameter(
    vm: &mut Vm,
    parameterized: super::super::object_template::ObjectTemplateId,
    c: Value,
) {
    assert!(
        vm.instantiate_object_template(parameterized, &[c])
            .is_none(),
        "one argument per parameter"
    );
}
