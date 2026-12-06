//! VM regressions: spread and environment values.

use super::*;

#[test]
fn spread_accumulates_without_user_methods_or_prototype_setters() {
    // ArrayAccumulation defines elements at the next index: elisions advance it, and neither
    // `push`, `apply`, `Reflect.construct` nor an inherited index setter is consulted.
    let source = "var push = Array.prototype.push, apply = Function.prototype.apply, construct = Reflect.construct, seen = 0;\n\
         Array.prototype.push = Function.prototype.apply = Reflect.construct = function () { seen++; };\n\
         Object.defineProperty(Array.prototype, 1, { set: function () { seen++; }, configurable: true });\n\
         function f() { return arguments.length; }\n\
         function C() { this.n = arguments.length; }\n\
         var a = [, ...[1], , 2, ,], b = [...'xy', ...[ , 3]];\n\
         var calls = [f(...[1, 2], 3), new C(0, ...[1, 2]).n];\n\
         Array.prototype.push = push; Function.prototype.apply = apply; Reflect.construct = construct; delete Array.prototype[1];\n\
         var result = [a.length, Object.keys(a).join(), b.join(), Object.keys(b).join(), calls.join(), seen].join('|');";
    assert_eq!(global_text(source, "result"), "5|1,3|x,y,,3|0,1,2,3|3,3|0");
}

#[test]
fn spread_of_a_branch_built_array_survives_collection() {
    // The consequent's array reaches AppendArray only through the conditional's result
    // register, which must stay a register root while the spread allocates its iterator.
    let mut vm = Vm::new(TestHost::default());
    let script = quench_runtime::Engine::specialize(
        "var x = 5; var out = []; for (var i = 0; i < 2000; i++) { var a = [...(x ? [x, i] : [])]; out.push(a[0] + a[1]); } var total = out[1999] * 10000 + out.length;",
        "spread-branch-array.js",
    )
    .unwrap();
    vm.execute(&script).unwrap();
    let name = vm.intern_atom("total");
    let total = vm.own_property(vm.core.realm.globals, name).unwrap();
    assert_eq!(total.as_number(), Some(20_042_000.0));
}

#[test]
fn environment_rest_gathers_nothing_from_too_few_values() {
    // A captured rest parameter lives in the environment; with fewer values than the fixed
    // parameters, it is empty (v2-web cbaf372c1 fixed an out-of-range slice here).
    let source = r#"
      function r(a, b, ...m) { const f = () => m; return f(); }
      const seen = [];
      for (let round = 0; round < 3; round++) {
        seen.push(r(), r(1), r(1, 2), r(1, 2, 3, 4));
      }
      print(JSON.stringify(seen.slice(0, 4)) + ' ' + seen.every((rest, index) => rest.length === [0, 0, 0, 2][index % 4]));
    "#;
    let run = assert_outcomes_agree_after(&[], source, Tier::Full);
    assert_eq!(run.outcome.printed, ["[[],[],[],[3,4]] true"]);
}
