//! VM regressions: lane element stores.

use super::*;

/// The `source` text of `proved_element_records_keep_semantics_when_array_storage_changes`.
const PROVED_ELEMENT_RECORDS_KEEP_SEMANTICS_WHEN_ARRAY_STORAGE_CHANGES_SOURCE: &str = r#"
      function scan(x, n, hook) {
        let t = 0, last;
        for (let i = 0; i < n; i++) { t = t + x[i]; last = x[i] = t * hook; }
        return t + ':' + last;
      }
      function walk(x, k, n, hook) {
        let t = 0;
        for (let i = 0; i < n; i++) { t = t + x[++k]; x[k] = t * hook; }
        return t;
      }
      function strictScan(x, n, hook) {
        'use strict';
        let t = 0;
        for (let i = 0; i < n; i++) { t = t + x[i]; x[i] = t * hook; }
        return t;
      }
      function bump(x, n) {
        for (let i = 0; i < n; i++) { x[i] = x[i] + 1; if (i % 3 === 0) x[x.length] = -i; }
        return x.join('|');
      }
      function cut(x, n) {
        let t = 0;
        for (let i = 0; i < n; i++) { t = t + x[i]; if (i === 2) x.length = 3; }
        return t + ':' + x.join('|');
      }
      const seen = [];
      let shared;
      const actions = {
        truncate(x) { x.length = 2; },
        grow(x) { for (let j = 0; j < 12; j++) x.push(j); },
        freeze(x) { Object.freeze(x); },
        share(x) { shared = x.slice(); },
        accessor(x) { Object.defineProperty(x, 4, { get() { return 1000; }, set(v) { seen.push('set' + v); } }); },
        hole(x) { delete x[4]; },
        splice(x) { x.splice(1, 2); },
        inherit(x) { delete x[5]; Array.prototype[5] = 7; },
      };
      function hookAt(at, action, x) {
        let calls = 0;
        return { valueOf() { if (++calls === at) action(x); return 1; } };
      }
      for (let round = 0; round < 2; round++) {
        for (const name of Object.keys(actions)) {
          const a = [1, 2, 3, 4, 5, 6, 7, 8];
          const b = [1, 2, 3, 4, 5, 6, 7, 8, 9];
          const c = [1, 2, 3, 4, 5, 6, 7, 8];
          shared = undefined;
          seen.push(name, scan(a, 8, hookAt(3, actions[name], a)), a.join('|'), String(shared));
          delete Array.prototype[5];
          seen.push(walk(b, -1, 8, hookAt(3, actions[name], b)), b.join('|'));
          delete Array.prototype[5];
          try { seen.push(strictScan(c, 8, hookAt(2, actions[name], c))); } catch (error) { seen.push(error.constructor.name); }
          seen.push(c.join('|'));
          delete Array.prototype[5];
        }
        seen.push(bump([0, 0, 0, 0, 0, 0, 0, 0], 8), bump([1, 2, 3, 4], 12), cut([1, 2, 3, 4, 5, 6], 6));
        seen.push(scan([0.5, 1.5], 2, 2), scan(new Float64Array([1, 2]), 2, 2), scan({ 0: 1, 1: 2 }, 2, 1), scan('ab', 2, 1));
      }
      print(seen.join(','));
    "#;

#[test]
fn proved_element_records_keep_semantics_when_array_storage_changes() {
    // Loop element reads and stores of a base the loop does not redefine run through the
    // lane's array storage proofs (`specialize_proved_arrays`). A `valueOf` mid-loop that
    // truncates, grows, freezes, shares, punches a hole in, splices or gives an accessor
    // to the array, an in-lane append or truncation, another array or a non-array in the
    // same register each retire the proof or miss it, with Node's results.
    let source = PROVED_ELEMENT_RECORDS_KEEP_SEMANTICS_WHEN_ARRAY_STORAGE_CHANGES_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "proved-element-records.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "truncate,NaN:NaN,1|3|6|NaN|NaN|NaN|NaN|NaN,undefined,NaN,1|3|6|NaN|NaN|NaN|NaN|NaN,NaN,1|3|NaN|NaN|NaN|NaN|NaN|NaN,grow,36:36,1|3|6|10|15|21|28|36|0|1|2|3|4|5|6|7|8|9|10|11,undefined,36,1|3|6|10|15|21|28|36|9|0|1|2|3|4|5|6|7|8|9|10|11,36,1|3|6|10|15|21|28|36|0|1|2|3|4|5|6|7|8|9|10|11,freeze,36:36,1|3|3|4|5|6|7|8,undefined,36,1|3|3|4|5|6|7|8|9,TypeError,1|2|3|4|5|6|7|8,share,36:36,1|3|6|10|15|21|28|36,1,3,3,4,5,6,7,8,36,1|3|6|10|15|21|28|36|9,36,1|3|6|10|15|21|28|36,set1010,accessor,1031:1031,1|3|6|10|1000|1016|1023|1031,undefined,set1010,1031,1|3|6|10|1000|1016|1023|1031|9,set1010,1031,1|3|6|10|1000|1016|1023|1031,hole,NaN:NaN,1|3|6|10|NaN|NaN|NaN|NaN,undefined,NaN,1|3|6|10|NaN|NaN|NaN|NaN|9,NaN,1|3|6|10|NaN|NaN|NaN|NaN,splice,NaN:NaN,1|4|6|12|19|27|NaN|NaN,undefined,NaN,1|4|6|12|19|27|36|NaN,NaN,1|3|8|14|21|29|NaN|NaN,inherit,37:37,1|3|6|10|15|22|29|37,undefined,37,1|3|6|10|15|22|29|37|9,37,1|3|6|10|15|22|29|37,1|1|1|1|1|1|1|1|0|-3|-6,2|3|4|5|1|-2|NaN|-5|NaN|NaN|-8|NaN,NaN:1|2|3,2:4,3:6,3:3,0ab:NaN,truncate,NaN:NaN,1|3|6|NaN|NaN|NaN|NaN|NaN,undefined,NaN,1|3|6|NaN|NaN|NaN|NaN|NaN,NaN,1|3|NaN|NaN|NaN|NaN|NaN|NaN,grow,36:36,1|3|6|10|15|21|28|36|0|1|2|3|4|5|6|7|8|9|10|11,undefined,36,1|3|6|10|15|21|28|36|9|0|1|2|3|4|5|6|7|8|9|10|11,36,1|3|6|10|15|21|28|36|0|1|2|3|4|5|6|7|8|9|10|11,freeze,36:36,1|3|3|4|5|6|7|8,undefined,36,1|3|3|4|5|6|7|8|9,TypeError,1|2|3|4|5|6|7|8,share,36:36,1|3|6|10|15|21|28|36,1,3,3,4,5,6,7,8,36,1|3|6|10|15|21|28|36|9,36,1|3|6|10|15|21|28|36,set1010,accessor,1031:1031,1|3|6|10|1000|1016|1023|1031,undefined,set1010,1031,1|3|6|10|1000|1016|1023|1031|9,set1010,1031,1|3|6|10|1000|1016|1023|1031,hole,NaN:NaN,1|3|6|10|NaN|NaN|NaN|NaN,undefined,NaN,1|3|6|10|NaN|NaN|NaN|NaN|9,NaN,1|3|6|10|NaN|NaN|NaN|NaN,splice,NaN:NaN,1|4|6|12|19|27|NaN|NaN,undefined,NaN,1|4|6|12|19|27|36|NaN,NaN,1|3|8|14|21|29|NaN|NaN,inherit,37:37,1|3|6|10|15|22|29|37,undefined,37,1|3|6|10|15|22|29|37|9,37,1|3|6|10|15|22|29|37,1|1|1|1|1|1|1|1|0|-3|-6,2|3|4|5|1|-2|NaN|-5|NaN|NaN|-8|NaN,NaN:1|2|3,2:4,3:6,3:3,0ab:NaN"
        ]
    );
}

#[test]
fn proved_element_stores_keep_the_backing_count_of_non_int32_values() {
    // Loop stores through the lane's array storage proofs replace elements in place: the
    // backing's count of non-int32 values, which native code proves int32 arrays by, stays
    // exact through them, in both directions.
    let source = r#"
      function store(x, n, v) { for (let i = 0; i < n; i++) x[i] = v; return x[0]; }
      globalThis.ints = [1, 2, 3, 4];
      globalThis.doubles = [1, 2, 3, 4];
      for (let round = 0; round < 50; round++) { store(ints, 4, 0.5); store(ints, 4, round); store(doubles, 4, 0.5); }
    "#;
    let program = Engine::specialize(source, "proved-element-counts.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    // The last round leaves `ints` all int32 (49) and `doubles` all 0.5. The backing's own count
    // is checked by the heap's array tests, which read it through the element arena.
    for (name, expected) in [("ints", Value::integer(49)), ("doubles", Value::number(0.5))] {
        let atom = vm.intern_atom(name);
        let array = vm.own_property(vm.realm.globals, atom).unwrap();
        for index in 0..4 {
            let element = vm
                .get_index(&program, array, Value::integer(index))
                .unwrap();
            assert_eq!(element, expected, "{name}[{index}]");
        }
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn lane_loops_make_array_literals_of_integers_and_objects_natively() {
    // An array literal of integers, a number computed in the loop and one object twice
    // (`Allocation::ArrayOf`) is made by the loop's native code, which reads the elements back
    // as the interpreter does; the loop leaves only where a collection is due. Expected value
    // is Node's.
    let source = r#"
      function run(n) {
        var t = 0;
        for (var i = 0; i < n; i++) {
          var o = { v: i };
          var a = [i, o, i + 1, o, 7];
          t = (t + a[0] + a[1].v + a[2] + a[3].v + a[4] + a.length) | 0;
        }
        return t;
      }
      var s = 0;
      for (var k = 0; k < 200; k++) s = (s + run(300)) | 0;
      print(s);
    "#;
    for (policy, osr) in
        compiled_loop_diagnostics(source, "lane-array-literal-loop.js", "run", &["36660000"])
    {
        assert!(
            osr.runs > 0,
            "{policy:?}: {osr:?}"
        );
    }
}

#[test]
fn loop_stores_to_packed_objects_write_like_the_interpreter() {
    // A loop region's stores through a field's slot, a packed object's inline word or an
    // arena slot (`emit_js_cached_field_slot`): Int32, double and object values written
    // there read back as the interpreter's.
    let source = r#"
      function Counter() { this.count = 0; this.step = 1; }
      function Pair(a, b) { this.car = a; this.cdr = b; }
      function bump(c, n) { for (var i = 0; i < n; i++) c.count = (c.count + c.step) | 0; return c.count; }
      function mix(p, n) { for (var i = 0; i < n; i++) { p.car = p.car + 0.5; p.cdr = (p.cdr + 1) | 0; } return p.car * 3 + p.cdr; }
      let total = 0;
      for (let r = 0; r < 400; r++) {
        const c = new Counter(); total = (total + bump(c, 100) + c.step) | 0;
        const p = new Pair(r, r * 2); total += mix(p, 50); p.car = { k: r }; total += p.car.k + p.cdr;
      }
      globalThis.answer = total;
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(748800.0));
}

#[test]
fn lane_element_stores_append_like_the_interpreter() {
    // A lane store at an array's length appends where [[Set]] would add the index: a
    // prototype setter, a non-writable length, a non-extensible or frozen array take the
    // interpreter's [[Set]], and an array two names share grows under both.
    let source = r#"(function () {
      function fill(r, n, v) { var k = 0; for (var i = 0; i < n; i++) r[k++] = v + i; return r.length + r[n - 1]; }
      var total = 0, seen = 0;
      for (var k = 0; k < 3000; k++) total = (total + fill([], 9, k) + fill(new Array(), 3, 1)) | 0;
      Object.defineProperty(Array.prototype, 5, { set(v) { seen += v; }, get() { return -1; }, configurable: true });
      for (var k = 0; k < 40; k++) total = (total + (fill([], 9, k) | 0)) | 0;
      delete Array.prototype[5];
      var fixed = [1, 2]; Object.defineProperty(fixed, "length", { writable: false });
      for (var k = 0; k < 40; k++) { try { total = (total + (fill(fixed, 4, k) | 0)) | 0; } catch (e) { total = (total + 7) | 0; } }
      var closed = Object.preventExtensions([0]);
      for (var k = 0; k < 40; k++) total = (total + (fill(closed, 3, k) | 0)) | 0;
      var frozen = Object.freeze([3, 4]);
      for (var k = 0; k < 40; k++) total = (total + (fill(frozen, 3, k) | 0)) | 0;
      var a = [], b = a; for (var k = 0; k < 40; k++) total = (total + fill(a, 5, k)) | 0;
      globalThis.answer = (total + seen + b.length + fixed.length + closed.length + frozen[1]);
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(4571092.0));
}

#[test]
fn lane_element_stores_fill_holes_like_the_interpreter() {
    // A lane store fills a hole of an extensible array that owns its elements when no
    // prototype claims the index; a prototype setter, a non-extensible array and shared
    // elements take the interpreter's [[Set]].
    let source = r#"(function () {
      function fill(a, n, v) { for (var i = 0; i < n; i++) a[i] = v + i; return a[n - 1]; }
      var total = 0, seen = 0, last = 0;
      for (var k = 0; k < 3000; k++) total = (total + fill(new Array(8), 8, k)) | 0;
      Object.defineProperty(Array.prototype, 3, { set(v) { seen++; last = v; }, get() { return -1; }, configurable: true });
      for (var k = 0; k < 50; k++) total = (total + fill(new Array(8), 8, k)) | 0;
      delete Array.prototype[3];
      var sealed = Object.preventExtensions(new Array(8));
      for (var k = 0; k < 50; k++) total = (total + (fill(sealed, 8, k) | 0)) | 0;
      var shared = new Array(8); var copy = shared;
      for (var k = 0; k < 50; k++) total = (total + fill(shared, 8, k)) | 0;
      globalThis.answer = (total + seen * 7 + last + (sealed[2] === undefined ? 1 : 2) + copy[7] + Object.keys(sealed).length);
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(4523109.0));
}

#[test]
fn literal_templates_hold_int32_elements_in_their_steps() {
    let source = "const t = { a: [1, -0, 2147483647, -2147483648, 2147483648, 1.5, null, 's', -7], b: [[0, -1], []] };\n\
        print(Object.is(t.a[1], -0) + ' ' + t.a.join() + ' ' + t.b[0][1] + ' ' + t.b.length);\n\
        const u = { a: [1, -0, 2147483647, -2147483648, 2147483648, 1.5, null, 's', -7], b: [[0, -1], []] };\n\
        print(t.a !== u.a && JSON.stringify(t) === JSON.stringify(u));";
    let program = Engine::specialize(source, "int-steps.js").unwrap();
    let steps: Vec<_> = program
        .literal_templates
        .iter()
        .flat_map(|steps| steps.iter().copied())
        .collect();
    for value in [1, 2147483647, -2147483648, 0, -1] {
        assert!(
            steps.contains(&quench_runtime::bytecode::LiteralStep::Int(value)),
            "{value}: {steps:?}"
        );
    }
    let held = |number: f64| {
        program.constants.iter().any(|constant| {
        matches!(constant, quench_runtime::bytecode::Constant::Number(value) if value.to_bits() == number.to_bits())
    })
    };
    assert!(
        held(-0.0) && held(2147483648.0) && held(1.5) && !held(2147483647.0),
        "{:?}",
        program.constants
    );
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&program).unwrap();
    assert_eq!(
        *output.borrow(),
        [
            "true 1,0,2147483647,-2147483648,2147483648,1.5,,s,-7 -1 2",
            "true",
        ]
    );
}

#[test]
fn constant_stores_route_proxy_indices_through_set_once() {
    let source = r#"
        function store(a, n) { for (let i = 0; i < n; ++i) a[i] = true; }
        function strict(a, n) { 'use strict'; for (let i = 0; i < n; ++i) a[i] = false; }
        const target = {};
        let count = 0, refused = 0;
        const proxy = new Proxy(target, { set(t, k, v, r) {
            if (t !== target || r !== proxy || typeof k !== 'string') throw Error('receiver');
            if (!v) { refused++; return false; }
            count++;
            return true;
        }});
        store(proxy, 1500);
        proxy['17'] = true;
        try { strict(proxy, 2); } catch (e) { print(e.name); }
        print([count, refused, Object.keys(target).length, String(proxy[0])].join(','));
        const forwarded = [];
        store(new Proxy(forwarded, {}), 5);
        print([forwarded.length, forwarded[0], forwarded[4]].join(','));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "proxy-indices.js").unwrap()).unwrap();
    assert_eq!(output.borrow().as_slice(), ["TypeError", "1501,1,0,undefined", "5,true,true"]);
}

#[test]
fn integer_fallback_does_not_prove_the_other_edge_of_an_indexed_read() {
    let source = r#"
        function magnitude(a) {
            let i = 0, sum = 0;
            while (i < a.length) {
                let x = a[i] || 0;
                if (x < 0) x = -x;
                sum += x;
                i++;
            }
            return sum;
        }
        print(magnitude([0, -3.5, , -4.5]), magnitude([0, -3, 0, -4]));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "fallback-join.js").unwrap()).unwrap();
    assert_eq!(output.borrow().as_slice(), ["8 7"]);
}
