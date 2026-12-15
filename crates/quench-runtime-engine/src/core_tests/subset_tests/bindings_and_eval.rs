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
fn direct_eval_binary_split_respects_looser_operators() {
    assert_eq!(
        output(
            "function f() { var q = 2; return [eval(\"q === 2 ? 'y' : 'n'\"), eval(\"q === 2, 'last'\"), eval(\"null ?? q === 2\")].join(); } print(f());"
        ),
        ["y,last,true"]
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
                .is_some_and(|atom| &program.atoms[atom.index()][..] == "from")
        })
        .unwrap();
    assert!(from.self_binding_slot.is_none());
    assert!(from.call_plan(&program).registers_only);
    program.validate().unwrap();
    assert_eq!(output(source), ["{\"value\":2,\"same\":true}|function:_parse:0|{\"value\":3,\"same\":true}|function:_parse:1|{\"value\":4,\"same\":true}|function:_parse:2|counter1|counter2|function5|function|TypeError|function,4|{\"value\":8,\"same\":true}|2,3".to_string()]);
}

