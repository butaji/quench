//! VM regressions: array iterator roots.

use super::*;

#[test]
fn array_iterator_advance_roots_owner_and_applies_index_transition() {
    for unspecialized in [false, true] {
        for native in [Native::ArrayKeys, Native::ArrayValues, Native::ArrayEntries] {
            for phase in ["value", "length", "item", "done"] {
                advance_case(unspecialized, native, phase);
            }
        }
    }
}

/// Executes `program` on `vm` and returns the `source` object that its `source()` factory builds.
fn instantiate_source(vm: &mut Vm, program: &quench_runtime::ResidualProgram) -> Value {
    vm.execute(program).unwrap();
    let atom = vm.intern_atom("source");
    let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
    vm.call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap()
}

/// Specializes `source`, or compiles it unspecialized when `unspecialized`.
fn compile_source(
    unspecialized: bool,
    source: &str,
    name: &str,
) -> quench_runtime::ResidualProgram {
    let program = if unspecialized {
        Engine::specialize_unspecialized(source, name)
    } else {
        Engine::specialize(source, name)
    };
    program.unwrap()
}

/// A source whose `length` and `0` getters throw or complete as `phase` names.
fn advance_source(phase: &str) -> String {
    format!(
        r#"function source() {{return {{
                    get length() {{$262.gc(); if ('{phase}'==='length') throw {{kind:'length'}}; return '{phase}'==='done'?0:2;}},
                    get 0() {{$262.gc(); if ('{phase}'==='item') throw {{kind:'item'}};return {{tag:42}};}}
                }};}}"#
    )
}

/// One advance of an array iterator of `native` over `advance_source(phase)`.
fn advance_case(unspecialized: bool, native: Native, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let program = compile_source(
        unspecialized,
        &advance_source(phase),
        "array-iterator-advance.js",
    );
    let source = instantiate_source(&mut vm, &program);
    let iterator = vm.array_iterator_native(&program, native, source).unwrap();
    let handles = [iterator, source].map(|v| vm.core.heap.weak_handle(v).unwrap());
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.iterator_next(&program, iterator);
    let throws = phase == "length" || (phase == "item" && native != Native::ArrayKeys);
    assert_eq!(result.is_err(), throws);
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    assert_eq!(
        vm.core.heap.weak_value(handles[0]),
        Some(iterator),
        "{native:?} {phase}"
    );
    match result {
        Ok(result) => assert_step_result(&mut vm, result, phase, native),
        Err(error) => assert_thrown_kind(&mut vm, &program, error, phase),
    }
    assert_iterator_record(&mut vm, iterator, phase, source);
    let owner = vm.core.heap.root(iterator);
    vm.collect_now(&program);
    assert_eq!(
        vm.core.heap.weak_value(handles[1]).is_none(),
        phase == "done"
    );
    vm.core.heap.release_root(owner);
    vm.collect_now(&program);
    for handle in handles {
        assert!(vm.core.heap.weak_value(handle).is_none());
    }
}

/// A failing step throws an object whose `kind` names the phase.
fn assert_thrown_kind(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    error: quench_runtime::JsError,
    phase: &str,
) {
    let atom = vm.intern_atom("kind");
    let kind = vm
        .own_property(error.thrown_value().unwrap(), atom)
        .unwrap();
    assert_eq!(vm.to_string(program, kind).unwrap(), phase);
}

/// The `done` flag of a step, and the value of a step that yields one.
fn assert_step_result(vm: &mut Vm, result: Value, phase: &str, native: Native) {
    let atom = vm.intern_atom("done");
    assert_eq!(
        vm.own_property(result, atom),
        Some(if phase == "done" {
            Value::TRUE
        } else {
            Value::FALSE
        })
    );
    if phase != "done" {
        let atom = vm.intern_atom("value");
        let value = vm.own_property(result, atom).unwrap();
        assert_yielded_value(vm, value, native);
    }
}

/// A keys step yields the key 0. Other steps yield the `tag` 42 object, which an entries step
/// holds as the second element of its pair.
fn assert_yielded_value(vm: &mut Vm, mut value: Value, native: Native) {
    if native == Native::ArrayEntries {
        value = vm
            .heap
            .array_elements(value)
            .map(|elements| {
                assert_eq!(elements[0].as_number(), Some(0.0));
                elements[1]
            })
            .expect("entry");
    }
    if native == Native::ArrayKeys {
        assert_eq!(value.as_number(), Some(0.0));
    } else {
        let atom = vm.intern_atom("tag");
        assert_eq!(
            vm.own_property(value, atom).unwrap().as_number(),
            Some(42.0)
        );
    }
}

/// The index, done flag and captured source of the iterator after one advance.
fn assert_iterator_record(vm: &mut Vm, iterator: Value, phase: &str, source: Value) {
    match vm.core.heap.iterator(iterator) {
        Some(quench_runtime::heap::IteratorRecord {
            index,
            done,
            source: owner,
            ..
        }) => {
            assert_eq!(
                *index,
                if phase == "length" || phase == "done" {
                    0
                } else {
                    1
                }
            );
            assert_eq!(*done, phase == "done");
            assert_eq!(
                *owner,
                if phase == "done" {
                    Value::UNDEFINED
                } else {
                    source
                }
            );
        }
        _ => panic!("iterator"),
    }
}

/// A source whose `length` getter reads the iterator again: the captured source must outlive that.
const CAPTURED_SOURCE: &str = r#"
            var iterator,nested=false;
            function lengthValue() {return {[Symbol.toPrimitive]() {
                nested=true;iterator.next();$262.gc();return 1;
            }};}
            function source() {return {
                get length() {return nested?0:lengthValue();},
                get 0() {$262.gc();return {tag:42};}
            };}
        "#;

#[test]
fn array_iterator_retains_captured_source_after_reentrant_completion() {
    for unspecialized in [false, true] {
        let mut vm = Vm::new(TestHost::default().with_test262());
        let program = compile_source(
            unspecialized,
            CAPTURED_SOURCE,
            "array-iterator-captured-source.js",
        );
        let source = instantiate_source(&mut vm, &program);
        let iterator = vm
            .array_iterator_native(&program, Native::ArrayValues, source)
            .unwrap();
        let atom = vm.intern_atom("iterator");
        vm.set_property(vm.core.realm.globals, atom, iterator)
            .unwrap();
        let handles = [source, iterator].map(|v| vm.core.heap.weak_handle(v).unwrap());
        let roots = vm.core.heap.root_count_for_test();
        let calls = vm.call_stack.active_call_roots.len();
        let result = vm.iterator_next(&program, iterator).unwrap();
        let value_atom = vm.intern_atom("value");
        let value = vm.own_property(result, value_atom).unwrap();
        let tag = vm.intern_atom("tag");
        assert_eq!(vm.own_property(value, tag).unwrap().as_number(), Some(42.0));
        assert_eq!(vm.core.heap.weak_value(handles[0]), Some(source));
        assert_eq!(vm.core.heap.root_count_for_test(), roots);
        assert_eq!(vm.call_stack.active_call_roots.len(), calls);
        assert!(
            matches!(vm.core.heap.iterator(iterator),Some(quench_runtime::heap::IteratorRecord {source,index:1,done:true,..}) if source.is_undefined())
        );
        vm.collect_now(&program);
        assert!(vm.core.heap.weak_value(handles[0]).is_none());
        assert_eq!(vm.core.heap.weak_value(handles[1]), Some(iterator));
        vm.set_property(vm.core.realm.globals, atom, Value::UNDEFINED)
            .unwrap();
        vm.collect_now(&program);
        assert!(vm.core.heap.weak_value(handles[1]).is_none());
    }
}
