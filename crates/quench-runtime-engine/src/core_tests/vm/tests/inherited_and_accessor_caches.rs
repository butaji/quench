//! VM regressions: inherited and accessor caches.

use super::*;

#[test]
fn lane_inherited_constants_follow_prototype_writes() {
    // A lane body takes an inherited method or value as the constant its prototype held when
    // it compiled, only while that prototype is unchanged: a value write (callable or not), a
    // swapped prototype and a change up the chain each read what the interpreter reads.
    let source = r#"
      function Task(id) { this.id = id; this.link = null; }
      Task.prototype.run = function (x) { return x + this.id; };
      Task.prototype.weight = 3;
      function Other(id) { this.id = id; this.link = null; }
      Other.prototype.run = function (x) { return x * 2 + this.id; };
      Other.prototype.weight = 5;
      function loop(tasks, rounds) {
        let t = 0;
        for (let r = 0; r < rounds; r++) {
          for (let i = 0; i < tasks.length; i++) { const k = tasks[i]; t = (t + k.run(r) + k.weight) % 1000003; }
        }
        return t;
      }
      const tasks = []; for (let i = 0; i < 20; i++) tasks.push(i % 5 === 0 ? new Other(i) : new Task(i));
      let total = loop(tasks, 3000);
      Task.prototype.weight = 11;                       // value write, non-callable
      total += loop(tasks, 500);
      Task.prototype.run = function (x) { return x - this.id; };   // method replaced
      total += loop(tasks, 500);
      Object.setPrototypeOf(tasks[3], Other.prototype); // prototype swapped
      total += loop(tasks, 500);
      Object.prototype.weightless = 1; Task.prototype.weight = 7;  // chain change and value write
      total += loop(tasks, 500);
      globalThis.answer = total;
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(1225140.0));
}

#[test]
fn lane_inherited_reads_fold_deep_sibling_chains() {
    // Receivers of sibling classes share one field shape and differ in prototype, whose
    // methods sit one to three links up; their reads fold to each prototype's value
    // (`Vm::native_field_read_descriptors`), and a replaced override reads as the interpreter's.
    let source = r#"
     (function () {
      function inherits(child, parent) { function I() {} I.prototype = parent.prototype; child.prototype = new I(); }
      function C(s) { this.s = s; }
      C.prototype.mark = function () { return this.s + 1; };
      C.prototype.run = function () { return this.mark() * 2 + this.kind(); };
      function U(s) { this.s = s; } inherits(U, C);
      U.prototype.kind = function () { return 1; };
      function E(s) { this.s = s; } inherits(E, U);
      function B(s) { this.s = s; } inherits(B, C);
      B.prototype.kind = function () { return 3; };
      function S(s) { this.s = s; } inherits(S, B);
      S.prototype.mark = function () { return this.s + 100; };
      const xs = [new U(1), new E(2), new B(3), new S(4)];
      let t = 0;
      for (let r = 0; r < 20000; r++) for (let i = 0; i < xs.length; i++) t += xs[i].run();
      S.prototype.mark = function () { return this.s + 1000; };
      for (let r = 0; r < 2000; r++) for (let i = 0; i < xs.length; i++) t += xs[i].run();
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(8748000.0));
}
