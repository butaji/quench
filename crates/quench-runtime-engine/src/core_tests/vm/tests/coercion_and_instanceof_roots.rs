//! VM regressions: coercion and instanceof roots.

use super::*;

#[test]
fn coerced_binary_operands_restore_roots_after_each_completion() {
    use oxc_ast::ast::BinaryOperator;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for kind in ["string", "numeric-string", "bigint"] {
            for (operator, token) in [
                (BinaryOperator::LessThan, "<"),
                (BinaryOperator::GreaterEqualThan, ">="),
                (BinaryOperator::Addition, "+"),
                (BinaryOperator::Subtraction, "-"),
            ] {
                for phase in ["success", "left", "right"] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = format!(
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
                    );
                    let program = compile(&source, "binary-coercion-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let atom = vm.intern_atom("operands");
                    let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                    let values = vm
                        .call_value(&program, factory, Value::UNDEFINED, &[])
                        .unwrap();
                    let (left, right) = vm
                        .heap
                        .array_elements(values)
                        .map(|elements| (elements[0], elements[1]))
                        .expect("operands");
                    let handles = [left, right].map(|value| vm.heap.weak_handle(value).unwrap());
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let result = vm.binary(&program, operator as u32, left, right);
                    assert_eq!(result.is_ok(), phase == "success", "{kind} {token} {phase}");
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    let result_handle = match result {
                        Ok(value) => {
                            let expected = match token {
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
                            };
                            assert_eq!(
                                vm.to_string(&program, value).unwrap(),
                                expected,
                                "{kind} {token}"
                            );
                            for (handle, value) in handles.iter().zip([left, right]) {
                                assert_eq!(vm.heap.weak_value(*handle), Some(value));
                            }
                            value.is_heap().then(|| vm.heap.weak_handle(value).unwrap())
                        }
                        Err(error) => {
                            let atom = vm.intern_atom("kind");
                            let kind = vm
                                .own_property(error.thrown_value().unwrap(), atom)
                                .unwrap();
                            assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
                            None
                        }
                    };
                    vm.collect_now(&program);
                    for handle in handles.into_iter().chain(result_handle) {
                        assert!(
                            vm.heap.weak_value(handle).is_none(),
                            "{kind} {token} {phase}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn equality_roots_the_opposite_primitive_during_object_coercion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for bigint in [false, true] {
            for reversed in [false, true] {
                for throws in [false, true] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = format!(
                        r#"function operand() {{return {{[Symbol.toPrimitive]() {{$262.gc();if ({throws}) throw {{kind:'coercion'}};return {bigint}?BigInt(43):String.fromCharCode(97,99);}}}};}}"#
                    );
                    let program = compile(&source, "equality-coercion-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let atom = vm.intern_atom("operand");
                    let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                    let object = vm
                        .call_value(&program, factory, Value::UNDEFINED, &[])
                        .unwrap();
                    let primitive = if bigint {
                        vm.heap.alloc(super::super::Cell::bigint(42.into()))
                    } else {
                        vm.heap.alloc_string("ab".into())
                    };
                    let handles =
                        [object, primitive].map(|value| vm.heap.weak_handle(value).unwrap());
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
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
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    match result {
                        Ok(value) => {
                            assert!(!value);
                            assert_eq!(
                                vm.to_string(&program, primitive).unwrap(),
                                if bigint { "42" } else { "ab" }
                            );
                            assert_eq!(vm.heap.weak_value(handles[1]), Some(primitive));
                        }
                        Err(error) => {
                            let atom = vm.intern_atom("kind");
                            let kind = vm
                                .own_property(error.thrown_value().unwrap(), atom)
                                .unwrap();
                            assert_eq!(vm.to_string(&program, kind).unwrap(), "coercion");
                        }
                    }
                    vm.collect_now(&program);
                    for handle in handles {
                        assert!(vm.heap.weak_value(handle).is_none());
                    }
                }
            }
        }
    }
}

#[test]
fn instanceof_roots_fresh_inputs_across_lookup_and_traversal() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for ordinary in [false, true] {
            for phase in ["success", "prototype", "traversal"] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = format!(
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
                );
                let program = compile(&source, "instanceof-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let atom = vm.intern_atom("operands");
                let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                let values = vm
                    .call_value(&program, factory, Value::UNDEFINED, &[])
                    .unwrap();
                let (value, constructor) = vm
                    .heap
                    .array_elements(values)
                    .map(|elements| (elements[0], elements[1]))
                    .expect("operands");
                let handles = [value, constructor].map(|v| vm.heap.weak_handle(v).unwrap());
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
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
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                match result {
                    Ok(result) => {
                        assert!(result, "ordinary={ordinary}");
                        for (handle, value) in handles.iter().zip([value, constructor]) {
                            assert_eq!(vm.heap.weak_value(*handle), Some(value));
                        }
                    }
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
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}

#[test]
fn instanceof_roots_detached_prototype_and_restores_cursor_after_throw() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for ordinary in [false, true] {
            for throws in [false, true] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = format!(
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
                );
                let program = compile(&source, "instanceof-detached-prototype.js").unwrap();
                vm.execute(&program).unwrap();
                let atom = vm.intern_atom("operands");
                let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                let operands = vm
                    .call_value(&program, factory, Value::UNDEFINED, &[])
                    .unwrap();
                let values = vm
                    .heap
                    .array_elements(operands)
                    .map(|elements| [elements[0], elements[1], elements[2]])
                    .expect("operands");
                let handles = values.map(|value| vm.heap.weak_handle(value).unwrap());
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let result = if ordinary {
                    vm.ordinary_has_instance(&program, values[1], values[0])
                } else {
                    vm.instanceof(&program, values[0], values[1])
                };
                assert_eq!(result.is_err(), throws);
                match result {
                    Ok(result) => assert!(!result),
                    Err(error) => {
                        let atom = vm.intern_atom("kind");
                        let kind = vm
                            .own_property(error.thrown_value().unwrap(), atom)
                            .unwrap();
                        assert_eq!(vm.to_string(&program, kind).unwrap(), "cursor");
                    }
                }
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                for (handle, value) in handles.iter().zip(values) {
                    assert_eq!(vm.heap.weak_value(*handle), Some(value));
                }
                vm.collect_now(&program);
                for handle in handles {
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn in_operator_decides_ordinary_objects_and_leaves_other_receivers_to_general_semantics() {
    let source = r#"
      function check(name, actual, expected) {
        if (!Object.is(actual, expected)) {
          throw new Error(name + ": " + String(actual) + " !== " + String(expected));
        }
      }
      const proto = { inherited: 1 };
      const object = Object.create(proto);
      object.own = 2;
      check("own", "own" in object, true);
      check("absent", "absent" in object, false);
      check("inherited", "inherited" in object, true);
      check("Object.prototype", "toString" in object, true);
      check("missing below Object.prototype", "nope" in object, false);
      const present = "own" in object;
      const missing = "nope" in object;
      check("value form present", present, true);
      check("value form absent", missing, false);
      if (!("own" in object)) throw new Error("jump form present");
      if ("nope" in object) throw new Error("jump form absent");

      let getterReads = 0;
      Object.defineProperty(object, "accessor", {
        get() { getterReads += 1; return 3; },
        configurable: true,
      });
      check("accessor", "accessor" in object, true);
      check("getter not run", getterReads, 0);
      const hidden = {};
      Object.defineProperty(hidden, "secret", { value: 1, enumerable: false });
      check("non-enumerable", "secret" in hidden, true);

      check("number key", 1 in { 1: "one" }, true);
      check("string number key", "1" in { 1: "one" }, true);
      check("number key absent", 2 in { 1: "one" }, false);

      const symbol = Symbol("s");
      const keyed = { [symbol]: 1 };
      check("symbol present", symbol in keyed, true);
      check("symbol absent", Symbol("s") in keyed, false);
      check("symbol inherited", symbol in Object.create(keyed), true);

      const array = [1, 2];
      check("array index", 0 in array, true);
      check("array end index", 2 in array, false);
      check("array length", "length" in array, true);
      function named() {}
      check("function prototype", "prototype" in named, true);

      const bare = Object.create(null);
      bare.x = 1;
      check("null prototype own", "x" in bare, true);
      check("null prototype absent", "y" in bare, false);

      const dictionary = {};
      for (let index = 0; index < 64; index += 1) dictionary["k" + index] = index;
      delete dictionary.k0;
      check("dictionary present", "k63" in dictionary, true);
      check("dictionary deleted", "k0" in dictionary, false);

      const primitives = [null, undefined, 1, 1.5, "text", true, 1n, Symbol("p")];
      for (let index = 0; index < primitives.length; index += 1) {
        let outcome = "no throw";
        try { "x" in primitives[index]; }
        catch (error) { outcome = error.name; }
        check("primitive " + index, outcome, "TypeError");
      }

      let trapCalls = 0;
      const proxy = new Proxy({ hidden: 1 }, {
        has(target, key) {
          trapCalls += 1;
          return key === "ghost" || Reflect.has(target, key);
        },
      });
      check("proxy ghost", "ghost" in proxy, true);
      check("proxy own", "hidden" in proxy, true);
      check("proxy absent", "none" in proxy, false);
      check("proxy trap ran", trapCalls, 3);
      const throwing = new Proxy({}, { has() { throw new RangeError("trap"); } });
      let threw = "no throw";
      try { "x" in throwing; }
      catch (error) { threw = error.name; }
      check("proxy throw", threw, "RangeError");
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "in-operator.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "in-operator.js").unwrap(),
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
