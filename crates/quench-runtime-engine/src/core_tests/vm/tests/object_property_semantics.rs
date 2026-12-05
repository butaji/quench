//! VM regressions: object property semantics.

use super::*;

/// The programs of `data_script_literals_evaluate_as_their_object_and_array_literals`, in order.
const DATA_SCRIPT_PROGRAMS: [&str; 17] = [
        r##"/* data */
var dataA = [{"id":1,"tags":["a","b"],"v":1.5},{"id":2,"tags":[],"v":-0}];
print(dataA.length + ":" + JSON.stringify(dataA) + ":" + Object.is(dataA[1].v, -0));"##,
        r##"// generated
let dataB = {"b":1,"2":2,"a":{"x":[true,false,null]},"b":3}
;print(Object.keys(dataB).join() + JSON.stringify(dataB));"##,
        r##"const dataC = {"s":"\u00e9\ud800 \u2028 é","n":1e400,"m":[1.0,2.5e-3]};print([dataC.s.length, dataC.n, dataC.m.join()].join("|"));"##,
        r##"globalThis.dataD = [1,2,3]; dataD.push(4); print(dataD.join());"##,
        r##"var dataF = {"__proto__":{"inherited":1},"own":2}; print([Object.keys(dataF).join(), dataF.inherited, Object.getPrototypeOf(dataF) === Object.prototype].join("|"));"##,
        r##"var dataG = [1,2] + 1; print(dataG);"##,
        r##"var dataH = [10,20][1]; print(dataH);"##,
        r##"var dataI = {"a":1}.a; print(dataI);"##,
        r##"var dataJ = [
1,
2
];
print(new Error("line").stack.split("\n")[1].trim().replace(/^at .*?(\d+):(\d+)\)?$/, "$1:$2"));"##,
        r##"let dataK = {"f":1};
function readK() { return dataK.f + 1; }
print(readK() + "|" + readK.toString());"##,
        r##"var dataM = [1,2,3,]; print(dataM.length);"##,
        r##"var dataO = {"a":1, "b": [1, {"c": "d"}]}  ; print(dataO.b[1].c);"##,
        r##"var dataP = ["x", "y"]
["length"]; print(dataP);"##,
        r##"var dataR = [[], {}, [[]]] ; print(JSON.stringify(dataR));"##,
        r##"var dataT = [1, 2], dataU = {"z": 26}; print(dataT.join() + dataU.z);"##,
        r##"var dataV = [{"k":1},{"k":2}]; dataV[0].k = 5; dataV[1].j = 3; print(JSON.stringify(dataV));"##,
        r##"var dataW = [1, 2]
print(dataW.join("+"));"##,
];

#[test]
fn data_script_literals_evaluate_as_their_object_and_array_literals() {
    // A script's first declaration or assignment of a JSON array or object builds its value
    // from the text (`compile::data_literal`); keys, numbers, strings, line positions, later
    // statements and the cases it leaves to the full parse (a `__proto__` key, a literal that
    // is an operand) give what the literal gives in Node.
    let expected = expected_outputs();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    for (index, program) in DATA_SCRIPT_PROGRAMS.iter().enumerate() {
        let name = format!("data_script_literals_{index}.js");
        vm.execute(&Engine::specialize(program, &name).unwrap())
            .unwrap();
    }
    assert_eq!(output.borrow().as_slice(), expected);
}

/// Printed output of each program in the test program list, in order.
fn expected_outputs() -> [&'static str; 17] {
    [
        r##"2:[{"id":1,"tags":["a","b"],"v":1.5},{"id":2,"tags":[],"v":0}]:true"##,
        r##"2,b,a{"2":2,"b":3,"a":{"x":[true,false,null]}}"##,
        r##"6|Infinity|1,0.0025"##,
        r##"1,2,3,4"##,
        r##"own|1|false"##,
        r##"1,21"##,
        r##"20"##,
        r##"1"##,
        r##"5:7"##,
        r##"2|function readK() { return dataK.f + 1; }"##,
        r##"3"##,
        r##"d"##,
        r##"2"##,
        r##"[[],{},[[]]]"##,
        r##"1,226"##,
        r##"[{"k":5},{"k":2,"j":3}]"##,
        r##"1+2"##,
    ]
}

/// The `source` text of `plain_data_equality_proves_only_plain_data`.
const PLAIN_DATA_EQUALITY_PROVES_ONLY_PLAIN_DATA_SOURCE: &str = r#"
      const sym = Symbol('s');
      const holey = [1, , 3];
      const extra = [1]; extra.foo = 1;
      const hidden = { a: 1 }; Object.defineProperty(hidden, 'h', { value: 1, enumerable: false });
      const cycle = { a: 1 }; cycle.self = cycle;
      const cycle2 = { a: 1 }; cycle2.self = cycle2;
      class K { constructor() { this.a = 1; } }
      globalThis.rows = [
        [1, 1, true], [NaN, NaN, true], [0, -0, false], ['a', 'a', true], [10n, 10n, true],
        [[1, [2, 'x']], [1, [2, 'x']], true], [[1, 2], [1, 3], false], [[1], [1, 2], false],
        [{ a: 1, b: { c: [1] } }, { b: { c: [1] }, a: 1 }, true], [{ a: 1 }, { a: 2 }, false],
        [{ a: 1 }, { a: 1, b: undefined }, false], [{ a: undefined }, { b: undefined }, false],
        [JSON.parse('[{"a":"x"}]'), [{ a: 'x' }], true],
        [hidden, { a: 1 }, true],
        [holey, [1, undefined, 3], false], [extra, [1], false],
        [{ a: 1, [sym]: 1 }, { a: 1, [sym]: 1 }, false], [{ get a() { return 1; } }, { a: 1 }, false],
        [{ constructor: Object }, { constructor: Object }, false], [new K(), new K(), false],
        [Object.create(null), Object.create(null), false], [new Date(1), new Date(1), false],
        [new Error('x'), new Error('x'), false], [new Number(1), new Number(1), false],
        [cycle, cycle2, false], [[1], { 0: 1 }, false],
      ];
    "#;

#[test]
fn plain_data_equality_proves_only_plain_data() {
    // Each row: [left, right, proved]. A proof needs plain data on both sides; anything else
    // stays unproved, even when a structural comparison would call it equal.
    let source = PLAIN_DATA_EQUALITY_PROVES_ONLY_PLAIN_DATA_SOURCE;
    let program = Engine::specialize(source, "plain-equality.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let rows_atom = vm.intern_atom("rows");
    let rows = vm.plain_named_get(vm.realm.globals, rows_atom).unwrap();
    let rows = vm
        .present_dense_elements(rows, 0..vm.heap.array(rows).unwrap().elements().len())
        .unwrap()
        .to_vec();
    for (index, row) in rows.into_iter().enumerate() {
        let row = vm.present_dense_elements(row, 0..3).unwrap().to_vec();
        assert_eq!(
            Some(vm.plain_data_equal(row[0], row[1])),
            row[2].as_bool(),
            "row {index}"
        );
    }
}

#[test]
fn comparisons_with_a_constant_on_the_left_compare_like_node() {
    // `C < r` compiles as `r > C` (`constant_right`), as values and as branch tests; results
    // and conversion calls match Node's (v26.12).
    let source = r#"
const vals = [0, -0, 1, -1, 2.5, NaN, Infinity, -Infinity, "1", "a", "", null, undefined, true, false, 10n, {valueOf() { return 3; }}, [2], [], Symbol.iterator];
const out = [];
for (const v of vals) {
  const r = [];
  for (const f of [x => 1 < x, x => 1 > x, x => 1 <= x, x => 1 >= x, x => 1 == x, x => 1 != x, x => 1 === x, x => 1 !== x,
                   x => "1" < x, x => null >= x, x => undefined == x, x => NaN < x, x => 0 === x, x => -0 >= x, x => 2n > x]) {
    try { r.push(f(v) ? 1 : 0); } catch (e) { r.push("E"); }
    try { if (f(v)) r.push("t"); else r.push("f"); } catch (e) { r.push("E"); }
  }
  out.push(r.join(""));
}
let calls = 0; const o = { valueOf() { calls++; return 5; } };
out.push(3 < o, 3 > o, 5 <= o, calls);
for (let i = 0; 64 > i; i++) calls++;
out.push(calls);
print(JSON.stringify(out));
"#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "constant-left.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"["0f1t0f1t0f1t0f1t0f1t0f0f1t1t1t","0f1t0f1t0f1t0f1t0f1t0f0f1t1t1t","0f0f1t1t1t0f1t0f0f0f0f0f0f0f1t","0f1t0f1t0f1t0f1t0f1t0f0f0f1t1t","1t0f1t0f0f1t0f1t1t0f0f0f0f0f0f","0f0f0f0f0f1t0f1t0f0f0f0f0f0f0f","1t0f1t0f0f1t0f1t1t0f0f0f0f0f0f","0f1t0f1t0f1t0f1t0f1t0f0f0f1t1t","0f0f1t1t1t0f0f1t0f0f0f0f0f0f1t","0f0f0f0f0f1t0f1t1t0f0f0f0f0f0f","0f1t0f1t0f1t0f1t0f1t0f0f0f1t1t","0f1t0f1t0f1t0f1t0f1t1t0f0f1t1t","0f0f0f0f0f1t0f1t0f0f1t0f0f0f0f","0f0f1t1t1t0f0f1t0f0f0f0f0f0f1t","0f1t0f1t0f1t0f1t0f1t0f0f0f1t1t","1t0f1t0f0f1t0f1t1t0f0f0f0f0f0f","1t0f1t0f0f1t0f1t1t0f0f0f0f0f0f","1t0f1t0f0f1t0f1t1t0f0f0f0f0f0f","0f1t0f1t0f1t0f1t0f1t0f0f0f1t1t","EEEEEEEE0f1t0f1tEEEE0fEE0fEEEE",true,false,true,3,67]"#
        ]
    );
}

#[test]
fn lane_blocks_keep_the_object_proofs_all_their_edges_share_like_the_interpreter() {
    // A block that only earlier blocks enter keeps the proofs every edge into it carries:
    // an object proved before a branch is not proved again after it, while one redefined
    // or changed on any path is.
    let source = r#"(function () {
      function T(s) { this.state = s; this.a = 1; this.b = 2; this.c = 3; }
      function U() { this.pad = 0; this.state = 1; this.a = 4; this.b = 5; this.c = 6; }
      function step(t, u, k) {
        var x = t.a;
        if (t.state == 0) { t.state = 1; x = x + t.b; } else if (k & 1) { t = u; x = x + t.c; } else { t.state = 0; }
        return x + t.a + t.c + t.state;
      }
      var t = new T(0), u = new U(), total = 0;
      for (var k = 0; k < 4000; k++) total = (total + step(k % 5 ? t : u, k % 3 ? u : t, k)) | 0;
      globalThis.answer = total;
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(40930.0));
}

/// The `source` text of `an_own_constant_hint_answers_for_its_object_until_the_object_is_written`.
const AN_OWN_CONSTANT_HINT_ANSWERS_FOR_ITS_OBJECT_UNTIL_THE_OBJECT_IS_WRITTEN_SOURCE: &str = r#"
      globalThis.Color = { Red: 0, Green: 1, Blue: 2 };
      globalThis.Twin = { Red: 0, Green: 1, Blue: 2 };
    "#;

fn global_value(vm: &mut Vm, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    vm.own_property(vm.realm.globals, atom).expect("a global")
}

#[test]
fn an_own_constant_hint_answers_for_its_object_until_the_object_is_written() {
    // `Vm::own_constant_hint_hit`: an enum-like object's member read as the value it held,
    // for that object only (another object of its layout misses) and until a write to any of
    // its values or a layout change retires the hint's watch.
    let source = AN_OWN_CONSTANT_HINT_ANSWERS_FOR_ITS_OBJECT_UNTIL_THE_OBJECT_IS_WRITTEN_SOURCE;
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize(source, "own-constant.js").unwrap();
    vm.execute(&program).unwrap();
    let color = global_value(&mut vm, "Color");
    let twin = global_value(&mut vm, "Twin");
    let green: quench_runtime::bytecode::Atom = 7;
    let index = vm
        .hold_own_constant_hint(None, green, color, Value::integer(1), 8)
        .expect("a hint");
    assert!(vm.own_constant_hint_live(index));
    assert_eq!(
        vm.own_constant_hint_hit(index, green, color),
        Some(Value::integer(1))
    );
    assert_eq!(
        vm.own_constant_hint_hit(index, green, twin),
        None,
        "another object of the layout"
    );
    assert_eq!(
        vm.own_constant_hint_hit(index, green + 1, color),
        None,
        "another name"
    );
    // A later Script of the same realm: `Vm::execute` installs a fresh realm for each program.
    vm.eval_script_source(&program, "Color.Blue = 5;", "write.js")
        .unwrap();
    assert!(
        !vm.own_constant_hint_live(index),
        "a write to the object retires the hint"
    );
    assert_eq!(vm.own_constant_hint_hit(index, green, color), None);
}
