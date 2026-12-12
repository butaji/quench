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
                let source = property_copy_operands_source(phase);
                let program = compile(&source, "copy-root-scope.js").unwrap();
                check_property_copy_release(&program, create, phase);
            }
        }
    }
}

fn property_copy_operands_source(phase: &str) -> String {
    format!(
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
    )
}

fn call_operands(vm: &mut Vm, program: &quench_runtime::ResidualProgram) -> Vec<Value> {
    let operands = call_global(vm, program, "operands", &[]);
    vm.heap
        .array_elements(operands)
        .map(|elements| elements.to_vec())
        .expect("operands")
}

fn copy_kind(create: bool) -> super::super::object_symbols::PropertyCopyKind {
    if create {
        super::super::object_symbols::PropertyCopyKind::CreateDataProperty
    } else {
        super::super::object_symbols::PropertyCopyKind::Set
    }
}

fn check_property_copy_release(
    program: &quench_runtime::ResidualProgram,
    create: bool,
    phase: &str,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let args = call_operands(&mut vm, program);
    let handles = args
        .iter()
        .map(|v| vm.heap.weak_handle(*v).unwrap())
        .collect::<Vec<_>>();
    let excluded = if phase == "excluded" {
        vec![vm.heap.alloc_string("first".into())]
    } else {
        vec![]
    };
    let atoms = (
        vm.intern_atom("first"),
        vm.intern_atom("later"),
        vm.intern_atom("rank"),
    );
    let excluded_handles = excluded
        .iter()
        .map(|value| vm.heap.weak_handle(*value).unwrap())
        .collect::<Vec<_>>();
    let roots = vm.heap.root_count_for_test();
    let calls = vm.active.call_roots.len();
    let result =
        vm.copy_enumerable_properties(program, args[0], args[1], &excluded, copy_kind(create));
    assert_property_copy_outcome(&mut vm, program, &result, create, phase);
    assert_eq!(vm.heap.root_count_for_test(), roots);
    assert_eq!(vm.active.call_roots.len(), calls);
    assert_property_copy_values(&mut vm, program, args[0], phase, atoms);
    vm.collect_now(program);
    for handle in handles.into_iter().chain(excluded_handles) {
        assert!(vm.heap.weak_value(handle).is_none());
    }
}

fn assert_property_copy_outcome(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    result: &Result<(), quench_runtime::JsError>,
    create: bool,
    phase: &str,
) {
    assert_eq!(
        result.is_ok(),
        matches!(phase, "success" | "excluded"),
        "create={create} {phase}"
    );
    if let Err(error) = result {
        if phase == "reject" {
            assert!(vm.format_error(program, error).contains("TypeError"));
        } else {
            assert_thrown_kind(vm, program, error, phase);
        }
    }
}

fn assert_thrown_kind(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    error: &quench_runtime::JsError,
    expected: &str,
) {
    let atom = vm.intern_atom("kind");
    let kind = vm
        .own_property(error.thrown_value().unwrap(), atom)
        .unwrap();
    assert_eq!(vm.to_string(program, kind).unwrap(), expected);
}

fn assert_property_copy_values(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    target: Value,
    phase: &str,
    (first_atom, later_atom, rank_atom): (
        quench_runtime::bytecode::Atom,
        quench_runtime::bytecode::Atom,
        quench_runtime::bytecode::Atom,
    ),
) {
    if phase != "keys" && phase != "excluded" {
        let value = vm.get_property(program, target, first_atom).unwrap();
        let rank = vm.get_property(program, value, rank_atom).unwrap();
        assert_eq!(rank, Value::number(42.0));
    }
    if phase == "success" || phase == "excluded" {
        let value = vm.get_property(program, target, later_atom).unwrap();
        assert_eq!(
            vm.get_property(program, value, rank_atom).unwrap(),
            Value::number(43.0)
        );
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
                let source = descriptor_snapshot_source(fails);
                let program = compile(&source, "snapshot-native-roots.js").unwrap();
                check_descriptor_snapshot_roots(&program, descriptors, fails);
            }
        }
    }
}

fn descriptor_snapshot_source(fails: bool) -> String {
    format!(
        r#"
                    function operands() {{return [1,new Proxy({{first:1,later:2}},{{
                        getOwnPropertyDescriptor(object,key) {{$262.gc();if ({fails} && key==='later') throw {{kind:'later'}};return {{value:{{rank:key==='first'?42:43}},writable:true,enumerable:true,configurable:true}};}},
                        get(object,key) {{$262.gc();if ({fails} && key==='later') throw {{kind:'later'}};return {{rank:key==='first'?42:43}};}}
                    }}),{{late:47}}];}}
                "#
    )
}

fn check_descriptor_snapshot_roots(
    program: &quench_runtime::ResidualProgram,
    descriptors: bool,
    fails: bool,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let args = call_operands(&mut vm, program);
    let source_handle = vm.heap.weak_handle(args[1]).unwrap();
    let later_handle = vm.heap.weak_handle(args[2]).unwrap();
    let atoms = intern_snapshot_atoms(&mut vm);
    let roots = vm.heap.root_count_for_test();
    let calls = vm.active.call_roots.len();
    let result = if descriptors {
        vm.object_get_own_property_descriptors(program, &args[1..2])
    } else {
        vm.object_assign(program, &args)
    };
    assert_eq!(result.is_err(), fails);
    if let Err(error) = &result {
        assert_thrown_kind(&mut vm, program, error, "later");
    }
    assert_eq!(vm.heap.root_count_for_test(), roots);
    assert_eq!(vm.active.call_roots.len(), calls);
    let result_handle = if let Ok(result) = result {
        assert_snapshot_result(&mut vm, program, result, descriptors, atoms);
        Some(vm.heap.weak_handle(result).unwrap())
    } else {
        None
    };
    vm.collect_now(program);
    assert!(vm.heap.weak_value(source_handle).is_none());
    assert!(vm.heap.weak_value(later_handle).is_none());
    if let Some(handle) = result_handle {
        assert!(vm.heap.weak_value(handle).is_none());
    }
}

fn intern_snapshot_atoms(
    vm: &mut Vm,
) -> (
    quench_runtime::bytecode::Atom,
    quench_runtime::bytecode::Atom,
    quench_runtime::bytecode::Atom,
    quench_runtime::bytecode::Atom,
) {
    (
        vm.intern_atom("first"),
        vm.intern_atom("rank"),
        vm.intern_atom("value"),
        vm.intern_atom("late"),
    )
}

fn assert_snapshot_result(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    result: Value,
    descriptors: bool,
    (first_atom, rank_atom, value_atom, late_atom): (
        quench_runtime::bytecode::Atom,
        quench_runtime::bytecode::Atom,
        quench_runtime::bytecode::Atom,
        quench_runtime::bytecode::Atom,
    ),
) {
    let first = vm.get_property(program, result, first_atom).unwrap();
    let first = if descriptors {
        vm.get_property(program, first, value_atom).unwrap()
    } else {
        first
    };
    assert_eq!(
        vm.get_property(program, first, rank_atom).unwrap(),
        Value::number(42.0)
    );
    if !descriptors {
        assert_eq!(
            vm.get_property(program, result, late_atom).unwrap(),
            Value::number(47.0)
        );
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

fn call_global(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    name: &str,
    args: &[Value],
) -> Value {
    let atom = vm.intern_atom(name);
    let function = vm.own_property(vm.realm.globals, atom).unwrap();
    vm.call_value(program, function, Value::UNDEFINED, args)
        .unwrap()
}
