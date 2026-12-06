//! VM regressions: lane equality decisions.

use super::*;

#[test]
fn lane_typeof_tests_decide_like_the_interpreter() {
    // A lane body decides a fused `typeof` test natively: an immediate value by its tag, a
    // heap value by its cell, negated or not, inlined into its caller or not.
    let source = r#"
      function isNumber(n) { return typeof n === "number"; }
      function isString(s) { return typeof s === "string"; }
      function notUndefined(v) { return typeof v !== "undefined"; }
      function kinds(v) { let k = 0; if (typeof v === "object") k += 1; if (typeof v === "function") k += 2; if (typeof v === "boolean") k += 4; if (typeof v === "symbol") k += 8; if (typeof v === "bigint") k += 16; return k; }
      function score(xs) { let t = 0; for (let i = 0; i < xs.length; i++) { const v = xs[i]; if (isNumber(v)) t += 1; if (isString(v)) t += 3; if (notUndefined(v)) t += 5; t += kinds(v) * 7; } return t; }
      const values = [0, -0, 1.5, NaN, 2 ** 31, "s", "", undefined, null, true, false, {}, [], function () {}, class {}, Symbol("x"), 10n, new Number(3), new String("t"), Object.create(null)];
      let total = 0;
      for (let r = 0; r < 2000; r++) total += score(values) + r % 7;
      globalThis.answer = (total);
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(805995.0));
}

#[test]
fn lane_loose_equality_decides_records_and_nullish_only() {
    // A lane body decides `==` and `!=` of object records, `null` and `undefined` and
    // Numbers natively; strings, Booleans, functions and objects converted to primitives
    // leave, and every pair reads what the interpreter reads.
    let source = r#"
      function P(v) { this.v = v; }
      const a = new P(1), b = new P(2), arr = [1], f = function () {};
      const values = [a, b, arr, null, undefined, 0, 1, 1.5, NaN, "1", "", true, false, f, { valueOf() { return 1; } }];
      function eq(x, y) { return x == y ? 1 : 0; }
      function ne(x, y) { if (x != y) return 2; return 3; }
      let total = 0;
      for (let r = 0; r < 300; r++)
        for (let i = 0; i < values.length; i++)
          for (let j = 0; j < values.length; j++) total += eq(values[i], values[j]) * (i + 1) + ne(values[i], values[j]) * (j + 1);
      globalThis.answer = total;
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(1290000.0));
}

#[test]
fn lane_equality_and_relations_of_int32_fields_and_parameters() {
    // Equalities and relations of an int32 field read and a parameter: two distinct int32
    // values are unequal without a Number decode (`Lowering::equality`), and doubles, NaN, -0
    // and large values decide every operator as the interpreter does.
    let source = r#"
     (function () {
      function V(m) { this.mark = m; }
      function score(v, mark) {
        let s = 0;
        if (v.mark == mark) s += 1; if (v.mark != mark) s += 2; if (v.mark < mark) s += 4;
        if (v.mark <= mark) s += 8; if (v.mark > mark) s += 16; if (v.mark >= mark) s += 32;
        if (mark === v.mark) s += 64; if (mark < v.mark) s += 128;
        return s;
      }
      const vs = [new V(0), new V(3), new V(-7), new V(100)];
      const marks = [0, 3, -7, 2.5, NaN, -0, 1e10, 100];
      let t = 0;
      for (let r = 0; r < 4000; r++) for (const v of vs) for (const m of marks) t += score(v, m);
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(9980000.0));
}

/// The `source` text of `lane_strict_equality_decides_like_the_interpreter`.
const STRICT_EQUALITY_SOURCE: &str = r#"
      function Pair(car, cdr) { this.car = car; this.cdr = cdr; }
      Pair.prototype.same = function (x) { return this.car === x; };
      Pair.prototype.differs = function (x) { if (this.car !== x) return 1; return 0; };
      Pair.prototype.count = function (xs) {
        let n = 0;
        for (let i = 0; i < xs.length; i++) { if (this.car === xs[i]) n += i + 1; if (xs[i] !== this.cdr) n += 3; }
        return n;
      };
      const o = {}, s1 = "ab" + String(1 + 1), big = 10n ** 20n;
      const values = [0, -0, 1, 1.5, NaN, Infinity, "ab2", s1, "ab", "", null, undefined, true, false, o, {}, big, 10n ** 20n, 7n, Symbol.iterator, [], 2 ** 31, -(2 ** 31)];
      let total = 0;
      for (let round = 0; round < 300; round++) {
        for (let i = 0; i < values.length; i++) {
          const p = new Pair(values[i], values[(i + round) % values.length]);
          for (let j = 0; j < values.length; j++) {
            if (p.same(values[j])) total += (i + 1) * (j + 2);
            total += p.differs(values[j]) * (j + 1);
          }
          total += p.count(values);
        }
      }
      function sc_assq(o, al) {
          while (al !== null) {
              if (al.car.car === o)
                  return al.car;
              al = al.cdr;
          }
          return false;
      }
      const keys = []; for (let i = 0; i < 40; i++) keys.push("ẜk" + i);
      let al = null; for (let i = 0; i < 40; i++) al = new Pair(new Pair(keys[i], i), al);
      let t = 0;
      for (let n = 0; n < 20000; n++) { const r = sc_assq(keys[n % 45 < 40 ? n % 45 : 0] , al); if (r !== false) t += r.cdr; else t -= 1; }
      globalThis.answer = total + t;
    "#;

#[test]
fn lane_strict_equality_decides_like_the_interpreter() {
    // A lane body decides `===` and `!==` of any pair natively: NaN, signed zeros, an
    // integer against its double, distinct strings and BigInts of equal contents, objects,
    // symbols and mixed kinds compare as the interpreter compares them, and a loop that
    // compares a non-Number keeps no Number proof of it past the comparison. Its body,
    // entered at the loop header, returns its own value: the record it completed at ran.
    let run = assert_tier_agrees(STRICT_EQUALITY_SOURCE, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(4307110.0));
}

#[test]
fn lane_loose_nullish_tests_follow_the_host_html_dda_capability() {
    // Node oracle: without IsHTMLDDA, loosely only `null` and `undefined` equal `null`.
    let source = r#"(function () {
      function Link(next) { this.next = next; }
      Link.prototype.count = function () { let n = 0, c = this; while (c != null) { n++; c = c.next; } return n; };
      Link.prototype.kinds = function (xs) {
        let s = 0;
        for (let i = 0; i < xs.length; i++) { if (xs[i] == null) s++; if (xs[i] != undefined) s += 10; }
        return s;
      };
      let list = null;
      for (let i = 0; i < 50; i++) list = new Link(list);
      const xs = [null, undefined, 0, false, '', {}, [], function () {}, 1.5, 'a', Symbol(), 10n, NaN];
      const dda = typeof $262 === 'object' ? [$262.IsHTMLDDA] : [];
      const values = xs.concat(dda);
      let total = 0;
      for (let r = 0; r < 3000; r++) total += list.count() + list.kinds(values);
      // Per round: 50 links, 2 + dda.length nullish values, 11 others.
      if (total !== 3000 * (50 + 2 + dda.length + 110)) throw Error('loose nullish ' + total);
    })();"#;
    let program = Engine::specialize(source, "lane-nullish.js").unwrap();
    for host in [TestHost::default(), TestHost::default().with_test262()] {
        for mode in [
            quench_runtime::ExecutionMode::Interpreted,
            quench_runtime::ExecutionMode::Compiled,
        ] {
            let mut vm = Vm::new(host.clone());
            vm.program_state.programs.enable_js_lane_methods();
            vm.set_execution_mode(mode);
            vm.execute(&program).unwrap();
        }
    }
}
