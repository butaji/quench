//! VM regressions: lane static and length reads.

use super::*;

#[test]
fn lane_nested_lengths_read_like_the_interpreter() {
    // A tokenizer's `this.input.length`: a nested read whose last step is a string's own
    // `length`, of empty, ASCII and wide strings, and an array's at the same sites, which
    // read what the interpreter reads.
    let source = r#"
      function Tokenizer(input) { this.input = input; this.pos = 0; }
      Tokenizer.prototype.remaining = function () { return this.input.length - this.pos; };
      function scan(t) { let n = 0; while (t.pos < t.input.length) { t.pos++; n++; } return n; }
      const inputs = ["", "abc", "x".repeat(70), "é€😀", [1, 2, 3, 4], [], new Array(9)];
      let total = 0;
      for (let r = 0; r < 300; r++) {
        for (const input of inputs) {
          const t = new Tokenizer(input);
          total += t.remaining() * 3 + scan(t) + t.remaining() + t.input.length;
        }
      }
      globalThis.answer = total;
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(135000.0));
}

#[test]
fn lane_array_length_reads_dense_length_only() {
    // A lane body reads a direct array's `length` from its record only while the array's
    // dense elements give it: a grown or truncated array, one that has held sparse elements,
    // an arguments object, a plain object and a string each read what the interpreter reads.
    let source = r#"
      function count(xs, rounds) {
        let t = 0;
        for (let r = 0; r < rounds; r++) {
          for (let i = 0; i < xs.length; i++) { t = (t + i + xs.length) % 1000003; }
        }
        return t;
      }
      function args() { return count(arguments, 50); }
      const dense = []; for (let i = 0; i < 20; i++) dense.push(i);
      let total = count(dense, 2000);
      dense.push(7); dense.length = 15;
      total += count(dense, 500);
      const sparse = [1, 2, 3]; sparse[60000] = 4;
      total += count(sparse, 1);
      sparse.length = 5;
      total += count(sparse, 500);
      total += args(1, 2, 3, 4);
      total += count({ length: 6 }, 500);
      total += count("hello", 500);
      globalThis.answer = total;
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(540398.0));
}

#[test]
fn lane_bodies_read_static_methods_after_leave_feedback() {
    // A method reading a captured constructor's own field (a static method) leaves its first
    // body at that read on every run; the next takes the read through the VM's cache
    // (`Vm::unit_fields_in_lane`), and a replaced static method reads as the interpreter reads.
    // Inside a function, as a CommonJS module's code is, the constructor is a capture.
    let source = r#"
     (function () {
      function Strength(v) { this.v = v; }
      Strength.stronger = function (a, b) { return a.v > b.v; };
      Strength.weakestOf = function (a, b) { return this.stronger(a, b) ? b : a; };
      Strength.WEAK = new Strength(1);
      function Constraint(s) { this.strength = s; }
      Constraint.prototype.pick = function (other) { return Strength.stronger(this.strength, other) ? 1 : 2; };
      const cs = []; for (let i = 0; i < 8; i++) cs.push(new Constraint(new Strength(i)));
      let total = 0;
      for (let r = 0; r < 4000; r++) for (let i = 0; i < cs.length; i++) total += cs[i].pick(Strength.WEAK);
      Strength.stronger = function (a, b) { return a.v < b.v; };
      for (let r = 0; r < 500; r++) for (let i = 0; i < cs.length; i++) total += cs[i].pick(Strength.WEAK);
      for (let r = 0; r < 4000; r++) for (let i = 0; i < cs.length; i++) total += Strength.weakestOf(cs[i].strength, Strength.WEAK).v;
      globalThis.answer = total;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(163500.0));
}

#[test]
fn lane_bodies_read_function_fields_natively() {
    // A lane body reads a function's own fields (static methods and data) through the
    // function's record (`ObjectHeader::prove_readable`); a replaced static method, a written
    // static field and a holder that names an object instead read as the interpreter reads.
    let source = r#"
     (function () {
      function Strength(v) { this.v = v; }
      Strength.stronger = function (a, b) { return a.v < b.v; };
      Strength.weakestOf = function (a, b) { return this.stronger(a, b) ? b : a; };
      Strength.LIMIT = 3;
      var holder = { S: Strength };
      function pick(a, b) { return Strength.weakestOf(a, b).v + Strength.LIMIT + holder.S.LIMIT; }
      var a = new Strength(1), b = new Strength(5);
      let t = 0;
      for (let i = 0; i < 20000; i++) t += pick(a, b);
      Strength.LIMIT = 10;
      for (let i = 0; i < 3000; i++) t += pick(a, b);
      Strength.stronger = function (x, y) { return x.v > y.v; };
      for (let i = 0; i < 3000; i++) t += pick(a, b);
      holder.S = { LIMIT: 100 };
      for (let i = 0; i < 3000; i++) t += pick(a, b);
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(691000.0));
}
