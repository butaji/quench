//! Values a body reads: this, truthiness, prototype folds, typeof, instanceof and in.

use super::*;

/// `this`, the truthiness of a value (a branch and a negation) and a number's negation run as
/// rows in the body, and print what the interpreter prints for every kind of value.
#[test]
fn this_truthiness_and_negation_print_what_the_interpreter_prints() {
    let (interpreted, compiled, [runs, _]) = run_both(
        "function f(a, b) { let c = this ? 1 : 0; if (!a) c = c + 10; if (b) c = c + 100; return c + -a + (!b ? 1000 : 0); }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k % 5, k % 3)) | 0;
         print(t); print(f(0, 0)); print(f(2.5, '')); print(f(-0, 'x')); print(f(NaN, null)); print(f('7', 1)); print(f.call(null, 1, 2));",
    );
    assert_eq!(interpreted, compiled);
    assert!(runs > 100, "the body ran {runs} times");
}

/// A field the receiver's prototype holds folds to the value the holder holds when the body is
/// compiled, under a dependency on the holder's values: a change a call inside the body makes is
/// seen by the read after the call (the body reads its invalidation word there), and a change
/// between runs retires the body.
#[test]
fn folded_prototype_reads_see_changes_a_call_in_the_body_makes() {
    let (interpreted, compiled, _) = run_both(
        "const proto = { scale: 3 }; const o = Object.create(proto); o.x = 2;
         function bump() { proto.scale = proto.scale + 1; }
         function area(p) { const a = p.x * p.scale; bump(); return a + p.x * p.scale; }
         let t = 0; for (let k = 0; k < 300; k++) { proto.scale = 3; t = (t + area(o)) | 0; }
         print(t); print(area(o)); proto.scale = 10; print(area(o));",
    );
    assert_eq!(interpreted, compiled);
}

/// `typeof`, `instanceof` and `in` are the interpreter's operations made in place by the step
/// helper, for every kind of operand: the body completes and prints what the interpreter prints.
#[test]
fn typeof_instanceof_and_in_run_in_a_body() {
    assert_bodies_never_leave(
        "function kind(v) { return (typeof v === 'number' ? 1 : 0) + (typeof v === 'string' ? 2 : 0) + (typeof v === 'function' ? 4 : 0) + (typeof v === 'undefined' ? 8 : 0); }
         function has(o, k) { return k in o ? 1 : 0; }
         function inst(v, c) { return v instanceof c ? 1 : 0; }
         const values = [1, 'a', function () {}, undefined, null, {}, [], 2.5]; let t = 0;
         for (let k = 0; k < 300; k++) t = (t + kind(values[k % 8]) + has({ p: 1 }, k % 2 ? 'p' : 'q') + inst([], k % 2 ? Array : Object)) | 0;
         print(t); print(kind(Symbol())); print(has([1, 2], 1)); print(has([1, 2], 'length')); print(inst(function () {}, Function));",
    );
    let (interpreted, compiled, _) = run_both(
        "function has(o, k) { return k in o; }
         function inst(v, c) { return v instanceof c; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + (has({ p: 1 }, 'p') ? 1 : 0) + (inst([], Array) ? 1 : 0)) | 0;
         print(t);
         try { has(5, 'p'); } catch (e) { print(e.constructor.name); }
         try { inst({}, 5); } catch (e) { print(e.constructor.name); }
         try { inst({}, { [Symbol.hasInstance]() { throw new Error('h'); } }); } catch (e) { print(e.message); }",
    );
    assert_eq!(interpreted, compiled);
}

