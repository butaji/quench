//! VM regressions: coercion and instanceof roots.

use super::*;
use oxc_ast::ast::BinaryOperator;

#[cfg(not(quench_profiled))]
#[path = "coercion_and_instanceof_roots/in_operator_script.rs"]
mod in_operator_script;
#[cfg(not(quench_profiled))]
use in_operator_script::IN_OPERATOR_SCRIPT;

/// Compiles `source` through the specialized or the unspecialized pipeline.
fn compile_for(specialized: bool, source: &str, name: &str) -> quench_runtime::ResidualProgram {
    if specialized {
        Engine::specialize(source, name)
    } else {
        Engine::specialize_unspecialized(source, name)
    }
    .unwrap()
}

/// Calls the global factory `name` with no arguments and returns the value it makes.
fn call_global_factory(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    name: &str,
) -> Value {
    let atom = vm.intern_atom(name);
    let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
    vm.call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap()
}

/// The two elements of the array `array`.
fn array_pair(vm: &Vm, array: Value) -> (Value, Value) {
    vm.core
        .heap
        .array_elements(array)
        .map(|elements| (elements[0], elements[1]))
        .expect("operands")
}

/// Checks that the `kind` property of a thrown object names the expected failure.
fn assert_error_kind(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    thrown: Value,
    expected: &str,
) {
    let atom = vm.intern_atom("kind");
    let kind = vm.own_property(thrown, atom).unwrap();
    assert_eq!(vm.to_string(program, kind).unwrap(), expected);
}

/// The root count and the active call roots an operation must restore when it completes.
fn call_marks(vm: &Vm) -> (usize, usize) {
    (
        vm.core.heap.root_count_for_test(),
        vm.call_stack.active_call_roots.len(),
    )
}

/// Checks that an operation has restored the root count and call roots it started with.
fn assert_marks_restored(vm: &Vm, marks: (usize, usize)) {
    assert_eq!(vm.core.heap.root_count_for_test(), marks.0);
    assert_eq!(vm.call_stack.active_call_roots.len(), marks.1);
}

/// The script whose two operands coerce through `Symbol.toPrimitive`, one of them throwing in `phase`.
fn coerced_operands_script(kind: &str, phase: &str) -> String {
    format!(
        r#"
                        function operands() {{return [
                            {{get [Symbol.toPrimitive]() {{$262.gc();if ('{phase}'==='left') throw {{kind:'left'}};
                                return function(hint) {{$262.gc();return '{kind}'==='bigint'?BigInt(42):'{kind}'==='numeric-string'?String.fromCharCode(52,50):String.fromCharCode(97,98);}};
                            }}}},
                            {{get [Symbol.toPrimitive]() {{$262.gc();if ('{phase}'==='right') throw {{kind:'right'}};
                                return function(hint) {{$262.gc();return '{kind}'==='bigint'?BigInt(7):'{kind}'==='numeric-string'?String.fromCharCode(55):String.fromCharCode(99);}};
                            }}}}
                        ];}}
                    "#
    )
}

/// The string form a successful coerced operation yields for its operator token and operand kind.
fn coerced_result_expectation(kind: &str, token: &str) -> &'static str {
    match token {
        "<" => {
            if kind == "bigint" {
                "false"
            } else {
                "true"
            }
        }
        ">=" => {
            if kind == "bigint" {
                "true"
            } else {
                "false"
            }
        }
        "+" => match kind {
            "bigint" => "49",
            "numeric-string" => "427",
            _ => "abc",
        },
        _ => {
            if kind == "string" {
                "NaN"
            } else {
                "35"
            }
        }
    }
}

/// Runs one coerced binary operation and checks that its operands stay rooted until it completes.
fn check_coerced_binary_case(
    specialized: bool,
    kind: &str,
    operator: BinaryOperator,
    token: &str,
    phase: &str,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = coerced_operands_script(kind, phase);
    let program = compile_for(specialized, &source, "binary-coercion-roots.js");
    vm.execute(&program).unwrap();
    let values = call_global_factory(&mut vm, &program, "operands");
    let (left, right) = array_pair(&vm, values);
    let handles = [left, right].map(|value| vm.core.heap.weak_handle(value).unwrap());
    let marks = call_marks(&vm);
    let result = vm.binary(&program, operator as u32, left, right);
    assert_eq!(result.is_ok(), phase == "success", "{kind} {token} {phase}");
    assert_marks_restored(&vm, marks);
    let result_handle = match result {
        Ok(value) => {
            assert_coerced_string(&mut vm, &program, value, kind, token);
            for (handle, value) in handles.iter().zip([left, right]) {
                assert_eq!(vm.core.heap.weak_value(*handle), Some(value));
            }
            value
                .is_heap()
                .then(|| vm.core.heap.weak_handle(value).unwrap())
        }
        Err(error) => {
            assert_error_kind(&mut vm, &program, error.thrown_value().unwrap(), phase);
            None
        }
    };
    assert_released_after_collection(
        &mut vm,
        &program,
        handles.into_iter().chain(result_handle),
        &format!("{kind} {token} {phase}"),
    );
}

/// Checks that a successful coerced operation yields the expected string form.
fn assert_coerced_string(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    value: Value,
    kind: &str,
    token: &str,
) {
    let expected = coerced_result_expectation(kind, token);
    assert_eq!(
        vm.to_string(program, value).unwrap(),
        expected,
        "{kind} {token}"
    );
}

/// Collects garbage and checks that every given handle has been released.
fn assert_released_after_collection(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    handles: impl IntoIterator<Item = quench_runtime::heap::WeakHandle>,
    label: &str,
) {
    vm.collect_now(program);
    for handle in handles {
        assert!(vm.core.heap.weak_value(handle).is_none(), "{label}");
    }
}

#[test]
fn coerced_binary_operands_restore_roots_after_each_completion() {
    for specialized in [true, false] {
        for kind in ["string", "numeric-string", "bigint"] {
            for (operator, token) in [
                (BinaryOperator::LessThan, "<"),
                (BinaryOperator::GreaterEqualThan, ">="),
                (BinaryOperator::Addition, "+"),
                (BinaryOperator::Subtraction, "-"),
            ] {
                for phase in ["success", "left", "right"] {
                    check_coerced_binary_case(specialized, kind, operator, token, phase);
                }
            }
        }
    }
}

/// The script whose operand coerces to a primitive, throwing when `throws` holds.
fn equality_operand_script(bigint: bool, throws: bool) -> String {
    format!(
        r#"function operand() {{return {{[Symbol.toPrimitive]() {{$262.gc();if ({throws}) throw {{kind:'coercion'}};return {bigint}?BigInt(43):String.fromCharCode(97,99);}}}};}}"#
    )
}

/// The primitive operand of an equality case: the BigInt 42, or the string "ab".
fn equality_primitive(vm: &mut Vm, bigint: bool) -> Value {
    if bigint {
        vm.core.heap.alloc(super::super::Cell::bigint(42.into()))
    } else {
        vm.core.heap.alloc_string("ab".into())
    }
}

/// Runs one equality comparison whose object operand coerces, and checks the roots it takes and releases.
fn check_equality_coercion_case(specialized: bool, bigint: bool, reversed: bool, throws: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = equality_operand_script(bigint, throws);
    let program = compile_for(specialized, &source, "equality-coercion-roots.js");
    vm.execute(&program).unwrap();
    let object = call_global_factory(&mut vm, &program, "operand");
    let primitive = equality_primitive(&mut vm, bigint);
    let handles = [object, primitive].map(|value| vm.core.heap.weak_handle(value).unwrap());
    let marks = call_marks(&vm);
    let result = if reversed {
        vm.equal(&program, object, primitive)
    } else {
        vm.equal(&program, primitive, object)
    };
    assert_eq!(
        result.is_ok(),
        !throws,
        "bigint={bigint} reversed={reversed} throws={throws}"
    );
    assert_marks_restored(&vm, marks);
    match result {
        Ok(value) => {
            assert!(!value);
            let expected = if bigint { "42" } else { "ab" };
            assert_eq!(vm.to_string(&program, primitive).unwrap(), expected);
            assert_eq!(vm.core.heap.weak_value(handles[1]), Some(primitive));
        }
        Err(error) => {
            assert_error_kind(&mut vm, &program, error.thrown_value().unwrap(), "coercion")
        }
    }
    vm.collect_now(&program);
    for handle in handles {
        assert!(vm.core.heap.weak_value(handle).is_none());
    }
}

#[test]
fn equality_roots_the_opposite_primitive_during_object_coercion() {
    for specialized in [true, false] {
        for bigint in [false, true] {
            for reversed in [false, true] {
                for throws in [false, true] {
                    check_equality_coercion_case(specialized, bigint, reversed, throws);
                }
            }
        }
    }
}

/// The script whose operands are a proxied prototype chain and a proxied constructor, with traps that throw in `phase`.
fn instanceof_fresh_operands_script(phase: &str) -> String {
    format!(
        r#"
                    function operands() {{
                        function C() {{}}
                        return [new Proxy(Object.create(C.prototype), {{getPrototypeOf(target) {{
                            $262.gc(); if ('{phase}'==='traversal') throw {{kind:'traversal'}};
                            return Reflect.getPrototypeOf(target);
                        }}}}), new Proxy(C, {{get(target,key) {{
                            $262.gc();
                            if (key===Symbol.hasInstance) return null;
                            if (key==='prototype' && '{phase}'==='prototype') throw {{kind:'prototype'}};
                            return Reflect.get(target,key);
                        }}}})];
                    }}
                "#
    )
}

/// Runs one instanceof check over fresh proxies, and checks the roots it takes and releases.
fn check_instanceof_fresh_case(specialized: bool, ordinary: bool, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = instanceof_fresh_operands_script(phase);
    let program = compile_for(specialized, &source, "instanceof-roots.js");
    vm.execute(&program).unwrap();
    let values = call_global_factory(&mut vm, &program, "operands");
    let (value, constructor) = array_pair(&vm, values);
    let handles = [value, constructor].map(|v| vm.core.heap.weak_handle(v).unwrap());
    let marks = call_marks(&vm);
    let result = if ordinary {
        vm.ordinary_has_instance(&program, constructor, value)
    } else {
        vm.instanceof(&program, value, constructor)
    };
    assert_eq!(
        result.is_ok(),
        phase == "success",
        "ordinary={ordinary} {phase}"
    );
    assert_marks_restored(&vm, marks);
    match result {
        Ok(result) => {
            assert!(result, "ordinary={ordinary}");
            for (handle, value) in handles.iter().zip([value, constructor]) {
                assert_eq!(vm.core.heap.weak_value(*handle), Some(value));
            }
        }
        Err(error) => assert_error_kind(&mut vm, &program, error.thrown_value().unwrap(), phase),
    }
    vm.collect_now(&program);
    for handle in handles {
        assert!(vm.core.heap.weak_value(handle).is_none());
    }
}

#[test]
fn instanceof_roots_fresh_inputs_across_lookup_and_traversal() {
    for specialized in [true, false] {
        for ordinary in [false, true] {
            for phase in ["success", "prototype", "traversal"] {
                check_instanceof_fresh_case(specialized, ordinary, phase);
            }
        }
    }
}

/// The script whose prototype lookup detaches `C.prototype`, and whose cursor throws when `throws` holds.
fn instanceof_detached_operands_script(throws: bool) -> String {
    format!(
        r#"
                    function operands() {{
                        function C() {{}}
                        Object.defineProperty(C,Symbol.hasInstance,{{value:null}});
                        return [new Proxy({{}},{{getPrototypeOf() {{
                            C.prototype={{}}; $262.gc();
                            return new Proxy({{}},{{getPrototypeOf() {{
                                $262.gc(); if ({throws}) throw {{kind:'cursor'}}; return null;
                            }}}});
                        }}}}),C,C.prototype];
                    }}
                "#
    )
}

/// Runs one instanceof check whose prototype cursor detaches or throws, and checks the roots it restores.
fn check_instanceof_detached_case(specialized: bool, ordinary: bool, throws: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = instanceof_detached_operands_script(throws);
    let program = compile_for(specialized, &source, "instanceof-detached-prototype.js");
    vm.execute(&program).unwrap();
    let operands = call_global_factory(&mut vm, &program, "operands");
    let values = vm
        .heap
        .array_elements(operands)
        .map(|elements| [elements[0], elements[1], elements[2]])
        .expect("operands");
    let handles = values.map(|value| vm.core.heap.weak_handle(value).unwrap());
    let marks = call_marks(&vm);
    let result = if ordinary {
        vm.ordinary_has_instance(&program, values[1], values[0])
    } else {
        vm.instanceof(&program, values[0], values[1])
    };
    assert_eq!(result.is_err(), throws);
    match result {
        Ok(result) => assert!(!result),
        Err(error) => assert_error_kind(&mut vm, &program, error.thrown_value().unwrap(), "cursor"),
    }
    assert_marks_restored(&vm, marks);
    for (handle, value) in handles.iter().zip(values) {
        assert_eq!(vm.core.heap.weak_value(*handle), Some(value));
    }
    vm.collect_now(&program);
    for handle in handles {
        assert!(vm.core.heap.weak_value(handle).is_none());
    }
}

#[test]
fn instanceof_roots_detached_prototype_and_restores_cursor_after_throw() {
    for specialized in [true, false] {
        for ordinary in [false, true] {
            for throws in [false, true] {
                check_instanceof_detached_case(specialized, ordinary, throws);
            }
        }
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn in_operator_decides_ordinary_objects_and_leaves_other_receivers_to_general_semantics() {
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source: IN_OPERATOR_SCRIPT,
            name: "in-operator.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(IN_OPERATOR_SCRIPT, "in-operator.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

#[test]
fn lane_instanceof_decides_like_the_interpreter() {
    // A lane body decides `instanceof` by the prototype chain: primitives, derived classes,
    // `Object`, a constructor with its own `@@hasInstance` and a reassigned `prototype`
    // answer as the interpreter answers them.
    let source = r#"
      function sc_Pair(car, cdr) { this.car = car; this.cdr = cdr; }
      function Other() { this.car = 1; }
      class Base { constructor() { this.car = 2; } }
      class Derived extends Base {}
      function Hooked() {}
      Object.defineProperty(Hooked, Symbol.hasInstance, { value: (v) => v === 7 });
      function isPair(p) { return p instanceof sc_Pair; }
      function count(xs, C) { let n = 0; for (let i = 0; i < xs.length; i++) { if (xs[i] instanceof C) n += i + 1; } return n; }
      const values = [new sc_Pair(1, 2), new Other(), null, undefined, 3, "s", new Derived(), new Base(), [], {}, Object.create(sc_Pair.prototype), 7, function () {}];
      let t = 0;
      for (let r = 0; r < 2000; r++) {
        for (let i = 0; i < values.length; i++) if (isPair(values[i])) t += i;
        t += count(values, sc_Pair) + count(values, Base) * 3 + count(values, Object) * 5 + count(values, Hooked) * 7;
        if (r === 1500) sc_Pair.prototype = { swapped: true };
      }
      globalThis.answer = t;
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(901022.0));
}
