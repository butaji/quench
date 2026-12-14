//! Language subset tests: closure environments.

use super::*;

#[test]
fn closure_free_parameter_lists_binding_apart_drop_unobservable_environment_copies() {
    // A list with defaults or patterns binds its names apart from the argument slots; with
    // no closure in the activation, its block and per-iteration environment copies are
    // unobservable, as they are for a simple list, so its locals move into registers.
    let source = r#"
        function f(e, t = !1) { if (e) { const n = t ? 1 : 2; return n; } for (let i = 0; i < 3; i++) { let k = i * 2; e = k; } return e; }
        print([f(1), f(1, true), f(0)].join());
        function g(a, { b } = { b: 5 }) { let s = 0; for (const x of [a, b]) { let y = x; s += y; } try { let z = s; throw z; } catch (q) { return q + arguments.length; } }
        print([g(1), g(1, { b: 2 })].join());
        function h(a = 1) { { let a2 = a; a = 7; } return a + typeof arguments[0]; }
        print([h(), h(3)].join());
    "#;
    let program = Engine::specialize(source, "parameters-apart.js").unwrap();
    program.compile_released();
    let f = &program.functions[1];
    assert!(
        f.instructions()
            .all(|instruction| instruction.op() != quench_runtime::bytecode::Op::CloneEnv)
    );
    program.validate().unwrap();
    assert_eq!(output(source), ["2,1,4", "7,5", "7undefined,7number"]);
}

#[test]
fn getters_that_make_closures_run_as_environment_activations() {
    // A getter whose body makes closures runs as an environment activation of its read
    // (`activate_getter_in_lane`), as its plain call would: its closures see its captures and
    // locals, a closure it returns outlives it, and a throw leaves through the read.
    let source = r#"
const out = [];
const make = (items, tag) => { let error; return {
  get error() { if (!error) error = items.map((x) => tag + x).filter((s) => s.length > 1); return error; },
  set error(e) { error = e; },
  get later() { const k = tag; return () => k + items.length; },
}; };
for (let round = 0; round < 3; round++) {
  const r = make([1, 2, 3], "t" + round);
  out.push(r.error.join(), r.error.length, r.later(), r.error === r.error);
  r.error = ["x"]; out.push(r.error.join());
}
class Holder { constructor(v) { this.v = v; } get doubled() { const f = (n) => n * 2; return [this.v].map(f)[0]; } }
const hs = [new Holder(2), new Holder(5)];
for (let i = 0; i < 3; i++) out.push(hs[i & 1].doubled);
const thrower = { get bad() { const f = () => { throw new Error("from getter"); }; return f(); } };
try { thrower.bad; } catch (e) { out.push(e.message); }
print(out.join("|"));
"#;
    assert_eq!(output(source), ["t01,t02,t03|3|t03|true|x|t11,t12,t13|3|t13|true|x|t21,t22,t23|3|t23|true|x|4|10|4|from getter".to_string()]);
}

/// The `source` text of `try_finally_bodies_keep_registers_only_activations`.
const TRY_FINALLY_BODIES_KEEP_REGISTERS_ONLY_ACTIVATIONS_SOURCE: &str = r#"
const out = [];
const desc = { value: undefined, configurable: true };
function install(target, v) {
  desc.value = v;
  try { Object.defineProperty(target, "k", desc); } finally { desc.value = undefined; }
  return target.k + (desc.value === undefined ? 1 : 0);
}
for (let i = 0; i < 3; i++) out.push(install({}, i));
function early(x) { try { if (x) return "try" + x; } finally { out.push("fin" + x); } return "after" + x; }
out.push(early(0), early(1));
function nested(x) {
  try { try { if (x > 1) return "inner"; } finally { out.push("a" + x); } if (x) return "outer"; } finally { out.push("b" + x); }
  return "none";
}
out.push(nested(0), nested(1), nested(2));
function caught(x) { try { if (x) throw new Error("e" + x); } catch (e) { return e.message; } finally { out.push("c" + x); } return "ok"; }
out.push(caught(0), caught(1));
function thrower() { try { throw new Error("t"); } finally { out.push("tf"); } }
try { thrower(); } catch (e) { out.push(e.message); }
function* gen() { try { yield 1; yield 2; } finally { out.push("gf"); } }
const g = gen(); out.push(g.next().value, JSON.stringify(g.return(9)));
function loop(n) { let s = 0; for (let i = 0; i < n; i++) { try { if (i === 2) continue; if (i === 4) break; s += i; } finally { s += 10; } } return s; }
out.push(loop(6));
print(out.join(","));
"#;

#[test]
fn try_finally_bodies_keep_registers_only_activations() {
    // A `try`/`finally` whose protected blocks never return emits no return path through
    // the finalizer (`finally_return_path`); one that returns keeps the path but names it in
    // no handler outside a generator, so its completion slot moves into a register. Either
    // body reaches no local and runs as a registers-only activation; returns, nested
    // finalizers, `catch`, loop exits and a generator's `return()` still run each finalizer
    // once.
    let source = TRY_FINALLY_BODIES_KEEP_REGISTERS_ONLY_ACTIVATIONS_SOURCE;
    let program = Engine::specialize(source, "finally-paths.js").unwrap();
    program.compile_released();
    // `install` never returns from its `try`; `early` does, through the finalizer's return
    // path, which no handler names outside a generator (`resumed_return`).
    for function in [&program.functions[1], &program.functions[2]] {
        assert!(!function.handlers.is_empty());
        assert!(function.call_plan(&program).registers_only);
    }
    program.validate().unwrap();
    assert_eq!(
        output(source),
        [
            "1,2,3,fin0,fin1,after0,try1,a0,b0,a1,b1,a2,b2,none,outer,inner,c0,c1,ok,e1,tf,t,gf,1,{\"value\":9,\"done\":true},54"
        ]
    );
}

/// The `source` text of `iteration_copies_run_in_environment_activations`.
const ITERATION_COPIES_RUN_IN_ENVIRONMENT_ACTIVATIONS_SOURCE: &str = r#"
const out = [];
// Each iteration's closure keeps its own block bindings; all share the function-level one.
const collect = (items) => {
  let shared = 0;
  const fs = [];
  for (const item of items) {
    const doubled = item * 2;
    fs.push(() => doubled + shared);
    shared += 1;
  }
  shared += 100;
  return fs.map((f) => f()).join();
};
for (let round = 0; round < 3; round++) out.push(collect([1, 2, 3]));
// An iteration that makes no closure copies nothing; a later one still sees the shared write.
const sparse = (items) => {
  let last = -1;
  let made = null;
  for (const item of items) {
    const seen = item;
    if (item === 2) made = () => seen + ":" + last;
    last = item;
  }
  return made ? made() : "none";
};
for (let round = 0; round < 3; round++) out.push(sparse([1, 2, 3, 4]));
// A closure assigning the shared binding from an earlier iteration.
const writer = (n) => {
  let total = 0;
  const adders = [];
  for (let i = 0; i < n; i++) { const k = i; adders.push(() => { total += k; }); }
  for (const add of adders) add();
  return total;
};
for (let round = 0; round < 3; round++) out.push(writer(5));
// Nested loops and a throw out of an iterated closure.
const nested = (rows) => {
  const fs = [];
  for (const row of rows) for (const cell of row) fs.push(() => row.length * 10 + cell);
  try { for (const f of fs) { if (f() > 30) throw new Error("big " + f()); } } catch (e) { return e.message; }
  return fs.map((f) => f()).join();
};
for (let round = 0; round < 3; round++) out.push(nested([[1, 2], [3]]), nested([[1, 2, 3, 4]]));
print(out.join("|"));
"#;

#[test]
fn iteration_copies_run_in_environment_activations() {
    // A loop whose block bindings a closure captures copies its environment each iteration
    // (`CloneEnv`); an arrow making such closures still runs as an environment activation
    // (`clone_environment_of`), each closure keeping its iteration's bindings while all
    // share the function-level ones, as a frame's copies do.
    let source = ITERATION_COPIES_RUN_IN_ENVIRONMENT_ACTIVATIONS_SOURCE;
    let program = Engine::specialize(source, "iteration-copies.js").unwrap();
    program.compile_released();
    let collect = &program.functions[1];
    assert!(
        collect
            .instructions()
            .any(|instruction| instruction.op() == quench_runtime::bytecode::Op::CloneEnv)
    );
    assert!(collect.call_plan(&program).environment_activation);
    program.validate().unwrap();
    assert_eq!(
        output(source),
        [
            "105,107,109|105,107,109|105,107,109|2:4|2:4|2:4|10|10|10|21,22,13|big 41|21,22,13|big 41|21,22,13|big 41"
        ]
    );
}

/// The `source` text of `closure_making_functions_with_parameters_in_registers_run_as_environment_activations`.
const CLOSURE_MAKING_FUNCTIONS_WITH_PARAMETERS_IN_REGISTERS_RUN_AS_ENVIRONMENT_ACTIVATIONS_SOURCE: &str = r#"
"use strict";
const out = [];
function scan(list, key) {
  let total = 0;
  const seen = [];
  for (let i = 0; i < list.length; i++) total += list[i][key];
  const report = () => seen.length + ":" + total;
  seen.push(total);
  return report();
}
function shift(n, step) { const marks = []; while (n > 0) { n -= step; marks.push(n); } const f = () => marks.join("/"); return f(); }
function guard(x, limit) { const msg = () => "over"; for (let i = 0; i < 3; i++) if (x > limit) throw new Error(msg()); return x; }
for (let round = 0; round < 3; round++) {
  out.push(scan([{ v: 1 }, { v: 2 }, { v: 3 }], "v"), shift(5, 2), shift(4), guard(1, 5));
  try { guard(5, 1); } catch (e) { out.push(e.message); }
}
print(out.join("|"));
"#;

#[test]
fn closure_making_functions_with_parameters_in_registers_run_as_environment_activations() {
    // A function that makes closures and loops keeps the parameters none of its closures
    // names in registers (`Compiler::promoted_local_plan`'s `parameters_only`), parameter `k`
    // in register `k` (`Function::parameters_promoted_in_place`). It still runs as an
    // environment activation (`CallPlan::environment_activation`, one-frame-one-call.md F6),
    // its call filling those registers: missing arguments are `undefined`, a parameter
    // written in the loop keeps its register, a throw leaves through the caller, and legacy
    // reflection sees the values passed.
    let source =
        CLOSURE_MAKING_FUNCTIONS_WITH_PARAMETERS_IN_REGISTERS_RUN_AS_ENVIRONMENT_ACTIVATIONS_SOURCE;
    let program = Engine::specialize(source, "parameters-in-registers.js").unwrap();
    program.compile_released();
    let scan = &program.functions[1];
    assert!(
        scan.instructions()
            .any(|instruction| instruction.op() == quench_runtime::bytecode::Op::MakeClosure)
    );
    assert_eq!(scan.parameters_promoted_in_place(), 2);
    assert!(scan.call_plan(&program).environment_activation);
    program.validate().unwrap();
    assert_eq!(
        output(source),
        ["1:6|3/1/-1|NaN|1|over|1:6|3/1/-1|NaN|1|over|1:6|3/1/-1|NaN|1|over"]
    );
    let sloppy = "function sl(a, b) { let s = 0; for (let i = 0; i < 2; i++) s += a; const g = () => s; return g() + sl.arguments.length; } \
        function drive(n) { let s = 0; for (let i = 0; i < 50; i++) s += n === 2 ? sl(i, 1) : sl(i, 1, 2); return s; } print(drive(2) + \",\" + drive(3));";
    assert_eq!(output(sloppy), ["2550,2600"]);
}

/// The `source` text of `arguments_passed_last_inside_try_statements_keep_their_values`.
const ARGUMENTS_PASSED_LAST_INSIDE_TRY_STATEMENTS_KEEP_THEIR_VALUES_SOURCE: &str = r#"
var depth = 0, out = [];
function wrap() { depth++; try { return run(this, arguments); } finally { depth--; } }
function late() { try { return run(this, arguments); } catch (e) { return "late:" + arguments.length; } }
function early() { try { check(arguments.length); } catch (e) { return run(null, arguments); } return "ok"; }
function run(self, args) { if (args[0] === "boom") throw new Error("boom"); var s = 0; for (var i = 0; i < args.length; i++) s += args[i]; return s; }
function check(n) { if (n > 2) throw new Error("many"); }
var total = 0;
for (var i = 0; i < 300; i++) { total += wrap(i, 1); total += early(1, 2, i); }
out.push(total, depth, early(1), late(1, 2), late("boom", 2));
try { wrap("boom"); } catch (e) { out.push(e.message, depth); }
print(out.join("|"));
"#;

#[test]
fn arguments_passed_last_inside_try_statements_keep_their_values() {
    // A body that passes its `arguments` object on inside a `try` (mobx's action wrappers:
    // `try { return run(this, arguments) } finally { … }`) keeps its passed values and makes the
    // object at the pass (`KeptArguments::Passes`), since `arguments_passed_last` traces handler
    // edges (one-frame-one-call.md F6 (d)). A read of the binding a handler may run after the
    // pass (`late`) still declines; one before any pass (`early`, whose pass is in its `catch`)
    // keeps. The expected output is Node's.
    let source = ARGUMENTS_PASSED_LAST_INSIDE_TRY_STATEMENTS_KEEP_THEIR_VALUES_SOURCE;
    let program = Engine::specialize(source, "arguments-passed-in-try.js").unwrap();
    program.compile_released();
    let named = |name: &str| {
        program
            .functions
            .iter()
            .find(|function| {
                function
                    .name
                    .is_some_and(|atom| program.atoms[atom as usize].to_string() == name)
            })
            .unwrap_or_else(|| panic!("function {name}"))
    };
    let (wrap, late, early) = (named("wrap"), named("late"), named("early"));
    assert!(!wrap.handlers.is_empty() && !early.handlers.is_empty());
    assert_eq!(
        wrap.kept_arguments(),
        Some(quench_runtime::bytecode::KeptArguments::Passes)
    );
    assert!(wrap.call_plan(&program).keeps_arguments);
    assert_eq!(late.kept_arguments(), None);
    assert!(!late.call_plan(&program).keeps_arguments);
    assert_eq!(
        early.kept_arguments(),
        Some(quench_runtime::bytecode::KeptArguments::Passes)
    );
    program.validate().unwrap();
    assert_eq!(output(source), ["90900|0|ok|3|late:2|boom|0"]);
}

/// The `source` text of `closure_making_arrows_run_as_environment_activations_with_their_lexical_this`.
const CLOSURE_MAKING_ARROWS_RUN_AS_ENVIRONMENT_ACTIVATIONS_WITH_THEIR_LEXICAL_THIS_SOURCE: &str = r#"
const out = [];
const obj = {
  v: 3,
  run() {
    const make = (k) => () => this.v + k;
    const fs = [];
    for (let i = 0; i < 4; i++) fs.push(make(i));
    return fs.map((f) => f()).join();
  },
  nested() {
    const outer = (a) => { const inner = (b) => (c) => this.v * a + b + c; return inner(a + 1); };
    return outer(2)(5);
  },
};
out.push(obj.run(), obj.nested());
// An arrow making a closure that escapes and mutates a captured parameter.
const counter = (n) => { const inc = () => ++n; const get = () => n; return [inc, get]; };
const [inc, get] = counter(10); inc(); inc(); out.push(get());
// Throws through an environment arrow.
const thrower = (x) => { const f = () => { throw new Error("e" + x); }; return f(); };
try { thrower(7); } catch (e) { out.push(e.message); }
// Recursion.
const fib = (n) => { const lazy = () => n; return n < 2 ? lazy() : fib(n - 1) + fib(n - 2); };
out.push(fib(15));
// IIFE named function expression inside an arrow, as minified code writes.
const w = (r) => function worker(e) { return e * 2 + r; }(r + 1);
let s = 0; for (let i = 0; i < 1000; i++) s += w(i); out.push(s);
// Arrow in a derived constructor after super().
class A { constructor() { this.a = 1; } }
class B extends A { constructor() { super(); const g = () => () => this.a + 1; this.b = g()(); } }
out.push(new B().b);
// Sloppy top-level arrow this.
const top = () => { const h = () => typeof this; return h(); };
out.push(top());
// Arrow reading arguments of its enclosing function.
function outerArgs() { const a = () => { const b = () => arguments.length; return b(); }; return a(); }
out.push(outerArgs(1, 2, 3));
// Many calls in a hot loop with a captured TDZ local.
const tdz = (x) => { let y = x; const r = () => y; y += 1; return r(); };
let t = 0; for (let i = 0; i < 5000; i++) t += tdz(i); out.push(t);
print(out.join(" "));
"#;

#[test]
fn closure_making_arrows_run_as_environment_activations_with_their_lexical_this() {
    // An arrow that makes closures runs as an environment activation
    // (`CallPlan::environment_activation`) whose `this` is its environment's; its
    // closures find that `this`, its captured parameters and locals as a frame's would,
    // and a throw or a recursive call leaves the activation as the frame it would be.
    let source =
        CLOSURE_MAKING_ARROWS_RUN_AS_ENVIRONMENT_ACTIVATIONS_WITH_THEIR_LEXICAL_THIS_SOURCE;
    assert_eq!(
        output(source),
        ["3,4,5,6 14 12 e7 610 1500500 2 object 3 12502500"]
    );
}

#[test]
fn closures_of_parameter_lists_binding_apart_split_their_activation() {
    // A list with defaults or patterns keeps each argument in a hidden slot no closure
    // names, so a closure-making body splits its activation as a simple list's does
    // (`selective_layout_is_safe`): only captured bindings live in its environment.
    let source = r#"
const out = [];
function g(e, t = 3) { let k = e + t; const f = () => k; return f(); }
out.push(g(1), g(1, 10));
function q(a, { b, c = a } = {}) { const add = (x) => x + a + b + c; return add(1); }
out.push(q(1, { b: 2 }), q(5, { b: 1, c: 0 }));
function cnt(n = 0, step = 1) { const fs = []; for (let i = 0; i < 3; i++) { fs.push(() => n + i * step); } return fs.map((f) => f()).join(); }
out.push(cnt(), cnt(10, 5));
function argsOf(a, b = 2) { const f = () => arguments.length + a + b; a = 100; return [f(), arguments[0]].join(); }
out.push(argsOf(1), argsOf(1, 1, 1));
function thr(a, b = a * 2) { const f = () => { throw b; }; try { f(); } catch (e) { return e + a; } }
out.push(thr(4));
function rec(n, acc = []) { const push = () => acc.push(n); push(); return n ? rec(n - 1, acc) : acc.join(""); }
out.push(rec(5));
function hot(x, y = 1) { const m = () => x * y; return m(); }
let s = 0; for (let i = 0; i < 20000; i++) s += hot(i, 2); out.push(s);
function tdz(a = 1) { const f = () => z; let r; try { r = f(); } catch (e) { r = e.constructor.name; } let z = a; return r + f(); }
out.push(tdz());
print(out.join(" "));
"#;
    let program = Engine::specialize(source, "parameters-apart-split.js").unwrap();
    program.compile_released();
    assert_eq!(
        program.functions[1].selective_capture_slots.as_deref(),
        Some(&[4][..])
    );
    program.validate().unwrap();
    assert_eq!(
        output(source),
        ["4 11 5 7 0,1,2 10,15,20 103,1 104,1 12 543210 399980000 ReferenceError1"]
    );
}

#[test]
fn environment_activations_drop_extra_arguments_nothing_observes() {
    // A strict callee that makes closures runs as an environment activation called with
    // more values than its parameters; without legacy reflection or an `arguments` read
    // nothing observes the extra ones, and one reading `arguments` keeps them.
    let source = r#"
"use strict";
const out = [];
function each(list, f) { let acc = 0; for (let i = 0; i < list.length; i++) acc += f(list[i], i, "x"); return acc; }
function one(e) { const g = () => e * 2; return g(); }
out.push(each([1, 2, 3, 4], one));
function twoArgs(e, t) { let k = e; const g = () => k + (t === undefined ? 100 : t); return g(); }
out.push(each([1, 2], twoArgs), twoArgs(5));
function counts(e) { const g = () => arguments.length + e; return g(); }
out.push(each([1, 2], counts));
print(out.join(" "));
"#;
    assert_eq!(output(source), ["20 4 105 9"]);
    let sloppy = "function sloppy(e) { const g = () => e; g(); return sloppy.arguments.length; } function drive(f) { let s = 0; for (let i = 0; i < 50; i++) s += f(i, 1, 2); return s; } print(drive(sloppy));";
    assert_eq!(output(sloppy), ["150"]);
}
