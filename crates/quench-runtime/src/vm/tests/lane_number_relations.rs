//! VM regressions: lane number relations.

use super::*;

#[test]
fn lane_math_sites_keep_math_semantics() {
    // A call site of a Math function computes Number arguments in place (`number::math_inline_call`):
    // NaN, signed zeros, infinities and int32 bounds, conversions whose valueOf runs once per
    // argument in order, Symbol and BigInt errors, and a Math.max replaced by a user function,
    // by another native, and by a shadowing global Math each keep Math's semantics. Expected
    // value is Node's.
    let source = r#"
      var out = [];
      function max2(x, y) { return Math.max(x, y); }
      function min2(x, y) { return Math.min(x, y); }
      function max0() { return Math.max(); }
      function max3(x, y, z) { return Math.max(x, y, z); }
      function floor1(x) { return Math.floor(x); }
      function pow2(x, y) { return Math.pow(x, y); }
      function show(v) { return Object.is(v, -0) ? "-0" : String(v); }
      var s = 0, i;
      for (i = 0; i < 300; i++) s += max2(i & 7, 3) + min2(i & 7, 3) + floor1(i / 3) + pow2(i & 3, 2);
      out.push(s);
      var values = [NaN, -0, 0, 1.5, -Infinity, Infinity, 2147483647, -2147483648, "7", null, undefined, true];
      for (i = 0; i < values.length; i++) {
        for (var j = 0; j < values.length; j++) {
          out.push(show(max2(values[i], values[j])) + "/" + show(min2(values[i], values[j])));
        }
        out.push(show(floor1(values[i])), show(pow2(values[i], 0.5)));
      }
      out.push(show(max0()), show(Math.min()), show(max3(1, NaN, 3)), show(max3(-0, 0, -0)));
      // valueOf runs once per argument, in order, even after a NaN.
      var log = [];
      var a = { valueOf: function () { log.push("a"); return 5; } };
      var b = { valueOf: function () { log.push("b"); return NaN; } };
      var c = { valueOf: function () { log.push("c"); return 9; } };
      for (i = 0; i < 3; i++) out.push(show(max3(a, b, c)), show(max2(c, a)), show(min2(a, 4)));
      out.push(log.join(""));
      // A Symbol throws; a BigInt throws.
      try { max2(1, Symbol()); } catch (e) { out.push(e.constructor.name); }
      try { max2(1n, 2); } catch (e) { out.push(e.constructor.name); }
      // Redefined Math.max, then a different native and a user function at the same site.
      var savedMax = Math.max;
      Math.max = function (x, y) { return "mine" + x + y; };
      out.push(max2(1, 2));
      Math.max = Math.min;
      out.push(max2(1, 2));
      Math.max = savedMax;
      out.push(max2(1, 2));
      var M = Math;
      globalThis.Math = { max: function () { return "shadow"; }, min: M.min, floor: M.floor, pow: M.pow };
      out.push(max2(1, 2));
      globalThis.Math = M;
      out.push(max2(1, 2));
      print(out.join("|"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "lane_math_sites_keep_math_semantics.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "17842|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN|NaN|NaN/NaN|-0/-0|0/-0|1.5/-0|-0/-Infinity|Infinity/-0|2147483647/-0|-0/-2147483648|7/-0|0/-0|NaN/NaN|1/-0|-0|0|NaN/NaN|0/-0|0/0|1.5/0|0/-Infinity|Infinity/0|2147483647/0|0/-2147483648|7/0|0/0|NaN/NaN|1/0|0|0|NaN/NaN|1.5/-0|1.5/0|1.5/1.5|1.5/-Infinity|Infinity/1.5|2147483647/1.5|1.5/-2147483648|7/1.5|1.5/0|NaN/NaN|1.5/1|1|1.224744871391589|NaN/NaN|-0/-Infinity|0/-Infinity|1.5/-Infinity|-Infinity/-Infinity|Infinity/-Infinity|2147483647/-Infinity|-2147483648/-Infinity|7/-Infinity|0/-Infinity|NaN/NaN|1/-Infinity|-Infinity|Infinity|NaN/NaN|Infinity/-0|Infinity/0|Infinity/1.5|Infinity/-Infinity|Infinity/Infinity|Infinity/2147483647|Infinity/-2147483648|Infinity/7|Infinity/0|NaN/NaN|Infinity/1|Infinity|Infinity|NaN/NaN|2147483647/-0|2147483647/0|2147483647/1.5|2147483647/-Infinity|Infinity/2147483647|2147483647/2147483647|2147483647/-2147483648|2147483647/7|2147483647/0|NaN/NaN|2147483647/1|2147483647|46340.950001051984|NaN/NaN|-0/-2147483648|0/-2147483648|1.5/-2147483648|-2147483648/-Infinity|Infinity/-2147483648|2147483647/-2147483648|-2147483648/-2147483648|7/-2147483648|0/-2147483648|NaN/NaN|1/-2147483648|-2147483648|NaN|NaN/NaN|7/-0|7/0|7/1.5|7/-Infinity|Infinity/7|2147483647/7|7/-2147483648|7/7|7/0|NaN/NaN|7/1|7|2.6457513110645907|NaN/NaN|0/-0|0/0|1.5/0|0/-Infinity|Infinity/0|2147483647/0|0/-2147483648|7/0|0/0|NaN/NaN|1/0|0|0|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN|NaN|NaN/NaN|1/-0|1/0|1.5/1|1/-Infinity|Infinity/1|2147483647/1|1/-2147483648|7/1|1/0|NaN/NaN|1/1|1|1|-Infinity|Infinity|NaN|0|NaN|9|4|NaN|9|4|NaN|9|4|abccaaabccaaabccaa|TypeError|TypeError|mine12|1|2|shadow|2"
        ]
    );
}

#[test]
fn numeric_binary_fast_paths_preserve_number_edges_and_generic_coercion() {
    let source = r#"
        function assert(condition) {
            if (!condition) throw new Error('numeric fast-path mismatch');
        }
        assert(Object.is(0 * -1, -0));
        assert(Object.is(-2 % 2, -0));
        assert(Object.is(0 / -1, -0));
        assert(Object.is((-2147483648) % -1, -0));
        assert(6 / 3 === 2);
        assert(1 / 2 === 0.5);
        assert((2147483647 + 1) === 2147483648);
        assert((1 << 31) === -2147483648);
        assert((1 << 33) === 2);
        assert((-1 >>> 0) === 4294967295);
        assert(!((0 / 0) < 1));

        let order = '';
        const left = { valueOf() { order += 'l'; return 9; } };
        const right = { valueOf() { order += 'r'; return 4; } };
        assert(left - right === 5 && order === 'lr');

        let mixedBigIntThrows = false;
        try { 1n - 1; } catch (error) { mixedBigIntThrows = true; }
        assert(mixedBigIntThrows);
    "#;
    let program = Engine::specialize(source, "numeric-binary-fast-paths.js").unwrap();
    Vm::new(TestHost::default()).execute(&program).unwrap();
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_number_arithmetic_falls_back_exactly() {
    assert_lane_matches_interpreter(
        LANE_NUMBER_ARITHMETIC_FALLS_BACK_EXACTLY_SOURCE,
        "js-jit-general-arithmetic.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_nullish_branches_preserve_html_dda_and_strictness() {
    assert_lane_matches_interpreter(
        r#"
      function loose(value) { if (value == null) return 1; return 0; }
      function notLoose(value) { if (value != null) return 1; return 0; }
      function strict(value) { if (value === null) return 1; return 0; }
      function notStrict(value) { if (value !== undefined) return 1; return 0; }
      for (let i = 0; i < 64; i++) {
        for (const value of [null, undefined, 0, false, '', {}, [], () => {}, $262.IsHTMLDDA]) {
          const isNullish = value === null || value === undefined || value === $262.IsHTMLDDA;
          if (loose(value) !== (isNullish ? 1 : 0)) throw Error('loose null');
          if (notLoose(value) !== (isNullish ? 0 : 1)) throw Error('loose inequality');
          if (strict(value) !== (value === null ? 1 : 0)) throw Error('strict null');
          if (notStrict(value) !== (value !== undefined ? 1 : 0)) throw Error('strict undefined');
        }
      }
    "#,
        "js-jit-nullish.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_number_relations_fall_back_exactly() {
    assert_lane_matches_interpreter(
        r#"
      function identity(value) { return value; }
      function less(left, right) { return identity(left < right); }
      function strictEqual(left, right) { return identity(left === right); }
      function notEqual(left, right) { return identity(left !== right); }
      function looseEqual(left, right) { return identity(left == right); }
      for (let index = 0; index < 48; index++) {
        if (less(index, index + 1) !== true) throw Error('numeric less-than');
        if (strictEqual(index, index) !== true) throw Error('numeric strict equality');
        if (notEqual(index, index + 1) !== true) throw Error('numeric strict inequality');
        if (looseEqual(index, index) !== true) throw Error('numeric loose equality');
      }
      if (less(0, -0) || !strictEqual(0, -0)) throw Error('signed zero relations');
      if (less(NaN, 1) || less(1, NaN) || strictEqual(NaN, NaN)) {
        throw Error('unordered numeric relations');
      }
      if (!notEqual(NaN, NaN)) throw Error('NaN inequality');
      if (!less(-Infinity, -1) || !less(1.5, Infinity)) throw Error('float relation');
      if (!less('10', '2')) throw Error('string comparison fallback');

      let coercions = 0;
      const boxed = { valueOf() { coercions++; return 4; } };
      if (!less(boxed, 5) || coercions !== 1) throw Error('relational coercion fallback');
      if (!looseEqual(boxed, 4) || coercions !== 2) throw Error('loose equality coercion fallback');
      let symbolThrew = false;
      try { less(Symbol('value'), 1); }
      catch (error) { symbolThrew = error instanceof TypeError; }
      if (!symbolThrew) throw Error('symbol relational fallback');
      if (strictEqual(Symbol('value'), Symbol('value'))) throw Error('symbol equality');
    "#,
        "js-jit-general-relations.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_dense_array_element_reads_fall_back_exactly() {
    assert_lane_matches_interpreter(
        LANE_DENSE_ARRAY_ELEMENT_READS_FALL_BACK_EXACTLY_SOURCE,
        "js-jit-general-dense-array-index.js",
        &[],
    );
}

#[test]
fn unary_operators_on_literals_fold_to_their_constants() {
    // `void` of a literal, `!` of a literal and the sign of a number fold at compile time;
    // signed zero, NaN, BigInt operands and string coercions keep their run-time results.
    let source = r#"
      const out = [];
      const z = -0, m = -(1), p = +2.5, n = -NaN;
      out.push(Object.is(z, -0), Object.is(-0, 0), m, p, Number.isNaN(n), 1 / -0);
      out.push(void 0, void "x", void (0), typeof void 0, void 0 === undefined);
      out.push(!0, !1, !"", !"a", !null, !(0), !NaN, !-0, !!1, !void 0);
      let x; out.push(x === void 0, x == void 0, x !== void 0);
      const o = { a: void 0, b: !0, c: !1 }; out.push(JSON.stringify(o), "a" in o, o.a);
      function f(a = void 0, b = !0) { return [a, b]; } out.push(f().join());
      out.push([void 0, !0, -1, +3].map(String).join());
      switch (!0) { case true: out.push("sw"); }
      out.push(-(-1), !!!0, !(!0), -"3", +"4", !1n, !0n, -(2 ** 2));
      out.push(typeof -0, (-0).toString(), 1 / (+(-0)));
      print(out.join("|"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "unary-folding.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "true|false|-1|2.5|true|-Infinity||||undefined|true|true|false|true|false|true|true|true|true|true|true|true|true|false|{\"b\":true,\"c\":false}|true||,true|undefined,true,-1,3|sw|1|true|false|-3|4|false|true|-4|number|0|-Infinity"
        ]
    );
}

#[test]
fn lane_relations_of_tagged_operands_compare_ints_and_numbers_like_the_interpreter() {
    // Operands only their tags type compare as int32 where both are ints, else as Numbers:
    // NaN, -0, the int32 bounds and doubles take the Number path.
    let source = r#"(function () {
      var STATE = 2;
      function rank(o, b) { var a = o.v; if (a < b) return 1; if (a == STATE) return 2; if (a >= b) return 3; return 4; }
      var xs = [1, 2, 3, 2.5, -0, 0, NaN, 2147483647, -2147483648, 1e300, 2.0000001];
      var total = 0;
      for (var k = 0; k < 4000; k++) {
        var o = { v: xs[k % xs.length] };
        total = (total * 5 + rank(o, xs[(k * 7) % xs.length])) % 1000003;
      }
      globalThis.answer = total;
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(61024.0));
}

#[test]
#[cfg(not(quench_profiled))]
fn typed_lane_numbers_keep_native_views_and_exact_recovery() {
    use crate::bytecode::Op;
    let source = include_str!("../../../tests/fixtures/typed-lane-numbers.js");
    let typescript = source
        .replace(
            "function accumulate(input, count)",
            "function accumulate(input: number, count: number): number",
        )
        .replace(
            "function scratch(input)",
            "function scratch(input: number): number",
        )
        .replace(
            "function mixed(input, flag)",
            "function mixed(input: number, flag: boolean): number | boolean",
        )
        .replace(
            "function preserve(input, flag)",
            "function preserve(input: number, flag: boolean): number",
        )
        .replace(
            "function floatingBranch(input)",
            "function floatingBranch(input: number): number",
        );
    for program in [
        Engine::specialize(source, "typed-lane-numbers.js"),
        Engine::specialize_typescript(&typescript, "typed-lane-numbers.ts"),
    ] {
        let program = program.unwrap();
        let mut vm = Vm::new(TestHost::default());
        vm.execute(&program).unwrap();
        let inputs = [
            0.0,
            -0.0,
            0.5,
            f64::from(i32::MIN),
            f64::from(i32::MAX),
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ];
        for name in [
            "accumulate",
            "scratch",
            "mixed",
            "preserve",
            "floatingBranch",
        ] {
            let id = program
                .functions
                .iter()
                .position(|body| {
                    body.header()
                        .name
                        .is_some_and(|atom| &program.atoms[atom as usize] == name)
                })
                .unwrap();
            let body = program.function(id);
            let instructions: Vec<_> = body.instructions().collect();
            let method = vm
                .compile_lane_method(
                    &program,
                    id as u32,
                    &|_, _| Vec::new(),
                    &|_| (0, 0),
                    Vec::new(),
                    &[],
                )
                .expect("typed lane method");
            let atom = vm.intern_atom(name);
            let function = vm.own_property(vm.realm.globals, atom).unwrap();
            for input in inputs {
                for count in [0, 1, 7] {
                    let arguments = [Value::number(input), Value::integer(count)];
                    let expected = vm
                        .call_value(&program, function, Value::UNDEFINED, &arguments)
                        .unwrap();
                    let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
                    registers[..arguments.len()].copy_from_slice(&arguments);
                    let pc = vm
                        .run_lane_method(
                            &method,
                            false,
                            super::super::program_store::ProgramId::MAIN,
                            &program,
                            registers.as_mut_ptr(),
                            Value::UNDEFINED,
                            std::ptr::null(),
                            std::ptr::null_mut(),
                        )
                        .settled(&mut registers, &instructions)
                        .expect("caller exit");
                    let instruction = instructions[pc];
                    assert_eq!(
                        instruction.op(),
                        Op::Return,
                        "{name}({input}, {count}) exited at {pc}"
                    );
                    let actual = registers[usize::from(instruction.register_a())];
                    assert_eq!(
                        actual.to_bits(),
                        expected.to_bits(),
                        "{name}({input}, {count})"
                    );
                }
            }
            if name != "accumulate" {
                continue;
            }
            let atom = vm.intern_atom("counting");
            let counting = vm.own_property(vm.realm.globals, atom).unwrap();
            let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
            registers[0] = Value::number(0.5);
            registers[1] = counting;
            let pc = vm
                .run_lane_method(
                    &method,
                    false,
                    super::super::program_store::ProgramId::MAIN,
                    &program,
                    registers.as_mut_ptr(),
                    Value::UNDEFINED,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                )
                .caller_pc()
                .expect("caller exit");
            assert_eq!(pc, 0, "a non-Number bound leaves before any coercion");
            let atom = vm.intern_atom("countCoercions");
            assert_eq!(
                vm.own_property(vm.realm.globals, atom),
                Some(Value::integer(0))
            );
            assert_eq!(
                vm.call_value(
                    &program,
                    function,
                    Value::UNDEFINED,
                    &[Value::number(0.5), counting]
                )
                .unwrap(),
                Value::number(0.890625)
            );
            assert_eq!(
                vm.own_property(vm.realm.globals, atom),
                Some(Value::integer(3)),
                "loop-bound coercion remains once per JS comparison"
            );
            for input_name in ["textInput", "bigInput", "coercing"] {
                let atom = vm.intern_atom(input_name);
                let input = vm.own_property(vm.realm.globals, atom).unwrap();
                let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
                registers[0] = input;
                registers[1] = Value::integer(1);
                let pc = vm
                    .run_lane_method(
                        &method,
                        false,
                        super::super::program_store::ProgramId::MAIN,
                        &program,
                        registers.as_mut_ptr(),
                        Value::UNDEFINED,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                    )
                    .caller_pc()
                    .expect("caller exit");
                assert!(
                    pc < instructions.len() && instructions[pc].op() != Op::Return,
                    "{input_name} must leave before numeric effects"
                );
                assert_eq!(
                    registers[0].to_bits(),
                    input.to_bits(),
                    "recover the original input"
                );
                let atom = vm.intern_atom("coercions");
                assert_eq!(
                    vm.own_property(vm.realm.globals, atom),
                    Some(Value::integer(0))
                );
                let result = vm.call_value(
                    &program,
                    function,
                    Value::UNDEFINED,
                    &[input, Value::integer(1)],
                );
                if input_name == "bigInput" {
                    assert!(result.is_err());
                } else if input_name == "coercing" {
                    assert_eq!(result.unwrap(), Value::number(3.9375));
                    assert_eq!(
                        vm.own_property(vm.realm.globals, atom),
                        Some(Value::integer(1))
                    );
                } else {
                    assert!(result.unwrap().as_number().unwrap().is_nan());
                }
            }
        }
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn typed_lane_nullish_branches_share_semantics_without_number_guards() {
    use crate::bytecode::Op;
    let program = Engine::specialize(r#"
      function loose(value) { let result=0; if (value==null) result=1; return result; }
      function strictNull(value) { let result=0; if (value===null) result=1; return result; }
      function strictUndefined(value) { let result=0; if (value===(void 0)) result=1; return result; }
      function reversed(value) { let result=1; if ((void 0)!=value) result=0; return result; }
      globalThis.nullValue=null;
      globalThis.undefinedValue=undefined;
      globalThis.zeroValue=0;
      globalThis.nanValue=NaN;
      globalThis.booleanValue=false;
      globalThis.objectValue={ valueOf() { throw 'must not coerce'; } };
      globalThis.arrayValue=[];
      globalThis.stringValue='';
      globalThis.bigValue=1n;
      globalThis.functionValue=function(){};
      globalThis.symbolValue=Symbol('nullish');
      globalThis.htmlValue=$262.IsHTMLDDA;
    "#, "typed-lane-nullish.js").unwrap();
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(&program).unwrap();
    for name in ["loose", "strictNull", "strictUndefined", "reversed"] {
        let id = program
            .functions
            .iter()
            .position(|body| {
                body.header()
                    .name
                    .is_some_and(|atom| &program.atoms[atom as usize] == name)
            })
            .unwrap();
        let body = program.function(id);
        let instructions: Vec<_> = body.instructions().collect();
        let method = vm
            .compile_lane_method(
                &program,
                id as u32,
                &|_, _| Vec::new(),
                &|_| (0, 0),
                Vec::new(),
                &[],
            )
            .expect("nullish lane method");
        let atom = vm.intern_atom(name);
        let function = vm.own_property(vm.realm.globals, atom).unwrap();
        for value_name in [
            "nullValue",
            "undefinedValue",
            "zeroValue",
            "nanValue",
            "booleanValue",
            "objectValue",
            "arrayValue",
            "stringValue",
            "bigValue",
            "functionValue",
            "symbolValue",
            "htmlValue",
        ] {
            let atom = vm.intern_atom(value_name);
            let value = vm.own_property(vm.realm.globals, atom).unwrap();
            let expected = vm
                .call_value(&program, function, Value::UNDEFINED, &[value])
                .unwrap();
            let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
            registers[0] = value;
            let pc = vm
                .run_lane_method(
                    &method,
                    false,
                    super::super::program_store::ProgramId::MAIN,
                    &program,
                    registers.as_mut_ptr(),
                    Value::UNDEFINED,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                )
                .settled(&mut registers, &instructions)
                .expect("caller exit");
            let instruction = instructions[pc];
            if name.starts_with("strict") || value.is_record() || value.heap_reference().is_none() {
                assert_eq!(
                    instruction.op(),
                    Op::Return,
                    "{name}({value_name}) exited at {pc}: {instructions:?}"
                );
                assert_eq!(
                    registers[usize::from(instruction.register_a())],
                    expected,
                    "{name}({value_name})"
                );
            } else {
                assert_eq!(
                    instruction.op(),
                    Op::JumpBinaryFalse,
                    "legacy heap values need IsHTMLDDA recovery"
                );
                assert_eq!(registers[0].to_bits(), value.to_bits());
            }
        }
    }
}
