//! Language subset tests: bindings and eval.

use super::*;

#[test]
fn global_function_calls_remain_generic_without_a_static_binding_proof() {
    let direct = Engine::specialize(
        "function target() { return 42; } function caller() { return target(); } print(caller());",
        "direct-call.js",
    )
    .unwrap();
    // Global declarations are writable properties, not immutable callee proofs.
    // The current compiler emits the general call for this binding domain.
    assert!(!direct.disassemble().contains("CallKnown"));
    assert_eq!(
        output(
            "function target(){return 42;} function caller(){return target();} print(caller());"
        ),
        ["42"]
    );
    assert_eq!(
        output(
            "function f(){return 1;} function g(){return f();} f=function(){return 2;}; print(g());"
        ),
        ["2"]
    );
}

#[test]
fn with_body_names_reach_enclosing_function_vars() {
    assert_eq!(
        output(
            "function f(o) { var x = 42; function inner(o) { with (o) { return x; } } return inner(o); } print(f({})); print(f({ x: 7 }));"
        ),
        ["42", "7"]
    );
}

#[test]
fn direct_eval_expressions_resolve_caller_bindings() {
    assert_eq!(
        output(
            "function local() { var q = 2; return eval('typeof q'); } print(local()); function declared() { eval('var C = function () { this.a = 1; }'); return eval('new C().a'); } print(declared()); function nested() { return eval(\"eval('var r = 2;'); typeof r\"); } print(nested());"
        ),
        ["number", "1", "number"]
    );
}

#[test]
fn direct_eval_binary_split_respects_looser_operators() {
    assert_eq!(
        output(
            "function f() { var q = 2; return [eval(\"q === 2 ? 'y' : 'n'\"), eval(\"q === 2, 'last'\"), eval(\"null ?? q === 2\")].join(); } print(f());"
        ),
        ["y,last,true"]
    );
}

/// A `var` read before any write is `undefined`, even when its frame slot moved into a
/// register of a reused frame (TOD-140: TypeScript's `(function (E) {...})(E || (E = {}))`).
#[test]
fn locals_read_before_their_first_write_are_undefined_in_reused_frames() {
    assert_eq!(
        output(
            "function junk() { var a = 'j1', b = 'j2', c = 'j3', d = 'j4', e = 'j5', h = 'j6', i = 'j7', k = 'j8', m = 'j9'; return [a, b, c, d, e, h, i, k, m].join(); }
             function g() { var A, B; f(A || (A = 1)); function f(x) { return x; } return [A, B, typeof B].join(); }
             function maybe() { var x; if (junk() === '') x = 1; return typeof x; }
             function assigned() { var y; y = 2; return y; }
             junk(); print(g()); junk(); print(maybe()); print(assigned());"
        ),
        ["1,,undefined", "undefined", "2"]
    );
}

/// A strict assignment to a name no scope binds statically resolves it before the right
/// side runs (`needs_strict_global_reference_capture`); that resolution meets only bindings
/// a `with` or `eval` makes, so it leaves the enclosing function's uncaptured locals in
/// registers (fflate's module body kept every local in its environment for one such
/// `onmessage = ...`), while `with` and `eval` bindings stay reachable.
#[test]
fn strict_global_assignment_keeps_enclosing_locals_in_registers() {
    let layout = "(function () { 'use strict'; for (var i = 0; i < 3; ++i) {} function g() { undeclared = 1; } return g; })";
    let program = Engine::specialize(layout, "strict-global.js").unwrap();
    let outer = program.disassemble();
    let outer = outer
        .split("\nfunction 2 ")
        .next()
        .unwrap()
        .split("\nfunction 1 ")
        .nth(1)
        .unwrap();
    assert!(!outer.contains("EnvLocal"), "{outer}");
    assert_eq!(
        output(
            "(function () { 'use strict'; for (var i = 0; i < 3; ++i) {} function g() { undeclared = 1; } try { g(); } catch (e) { print(e.constructor.name + ':' + i); } })();"
        ),
        ["ReferenceError:3"]
    );
    assert_eq!(
        output(
            "function a() { eval('var z = 1'); var local = 7; function g() { 'use strict'; z = local + 2; } g(); return z; } print(a());
             var o = { w: 1 }; with (o) { (function () { 'use strict'; w = 3; })(); } print(o.w);
             function b() { var keep = 1; function c() { eval('var m = 4'); function d() { 'use strict'; m = keep + 10; } d(); return m; } return c(); } print(b());
             print(typeof z + typeof w + typeof m);"
        ),
        ["9", "3", "11", "undefinedundefinedundefined"]
    );
}

/// The `source` text of `own_name_reads_load_the_callee`.
const OWN_NAME_READS_LOAD_THE_CALLEE_SOURCE: &str = r#"
const out = [];
const api = {
  from: function from(value, depth) { if (depth > 0) return from(value + 1, depth - 1); return { value, same: from === api.from }; },
  parse: function _parse(x) { return [typeof _parse, _parse.name, x].join(":"); },
};
for (let i = 0; i < 3; i++) out.push(JSON.stringify(api.from(i, 2)), api.parse(i));
const captured = function counter(n) { const again = () => counter.name + n; return again(); };
out.push(captured(1), captured(2));
const viaEval = function named(x) { return eval("typeof named + x"); };
out.push(viaEval(5));
const sloppy = function rebind() { rebind = 1; return typeof rebind; };
out.push(sloppy());
const strict = function locked() { "use strict"; try { locked = 1; } catch (e) { return e.constructor.name; } return "no"; };
out.push(strict());
const gen = function* g(n) { yield typeof g; yield n; };
out.push([...gen(4)].join());
const bound = api.from.bind(null);
out.push(JSON.stringify(bound(7, 1)));
out.push([1, 2].map(function m(x) { return m.length + x; }).join());
print(out.join("|"));
"#;

#[test]
fn own_name_reads_load_the_callee() {
    // A function expression reads its own name as `LoadCallee`; with no closure, eval or
    // `with` able to reach the name's slot, the slot goes (`drop_unread_self_binding`) and
    // the body runs as a registers-only activation. A captured, eval-visible, assigned or
    // generator name keeps its slot and reads it as before.
    let source = OWN_NAME_READS_LOAD_THE_CALLEE_SOURCE;
    let program = Engine::specialize(source, "own-name.js").unwrap();
    program.compile_released();
    let from = program
        .functions
        .iter()
        .find(|function| {
            function
                .name
                .is_some_and(|atom| &program.atoms[atom as usize][..] == "from")
        })
        .unwrap();
    assert!(from.self_binding_slot.is_none());
    assert!(from.call_plan(&program).registers_only);
    program.validate().unwrap();
    assert_eq!(output(source), ["{\"value\":2,\"same\":true}|function:_parse:0|{\"value\":3,\"same\":true}|function:_parse:1|{\"value\":4,\"same\":true}|function:_parse:2|counter1|counter2|function5|function|TypeError|function,4|{\"value\":8,\"same\":true}|2,3".to_string()]);
}

#[test]
fn function_information_reads_through_prototype_chains_keep_their_values() {
    // `name` and `length` read through chains of plain objects skip the function-information
    // walk (`chain_reaches_function`), while a chain that reaches a function, directly or
    // past plain objects, still reads its own `name` and `length`, renamed or not. Node 26
    // prints the same.
    let source = r#"
(function () {
const out = [];
function foo(a, b) {}
const viaFn = Object.create(foo);
const viaObj = Object.create(Object.create(foo));
pub const plain = { name: "p", length: 3 };
const bare = {};
let s = "";
for (let i = 0; i < 2000; i++) { const o = [viaFn, viaObj, plain, bare][i % 4]; s = String(o.name) + o.length; }
out.push(s, viaFn.name + viaFn.length, viaObj.name + viaObj.length, plain.name + plain.length, String(bare.name) + bare.length);
class K { static m() {} }
out.push(Object.create(K).name, Object.create(K.m).name, Object.create(K.m).length);
Object.defineProperty(foo, "name", { value: "renamed" });
out.push(viaObj.name, Object.create(Object.create(Object.create(foo))).name);
print(out.join(" "));
})();
"#;
    assert_eq!(
        output(source),
        ["undefinedundefined foo2 foo2 p3 undefinedundefined K m 0 renamed renamed"]
    );
}
