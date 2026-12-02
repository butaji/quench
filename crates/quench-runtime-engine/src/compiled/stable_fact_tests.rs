//! Stable facts: what a lowering folds under code dependencies, and that changing one
//! retires the code that folded it.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;


/// Installs a method cache entry for `owner.atom`, as a call site's first call does.
fn name_in_a_method_cache(vm: &mut Vm, owner: Value, atom: Atom) {
    let callee = vm.own_property(owner, atom).unwrap();
    let shape = vm.heap_reads().object_record(owner).unwrap().shape();
    let target = vm.call_target(callee).unwrap();
    let slot = vm.shape_slot(shape, atom).unwrap() as u16;
    let site = vm.method_caches.len();
    vm.method_caches
        .push([quench_runtime::vm::EMPTY_METHOD_CACHE; 2]);
    vm.record_method_cache(
        site,
        quench_runtime::vm::MethodCache {
            shape,
            atom,
            proto: owner,
            callee,
            guard: quench_runtime::vm::MethodGuard {
                owner,
                owner_shape: shape,
                slot,
                depth: 0,
            },
            target: Some(target),
        },
    );
}



/// The prototype of the object the global `name` holds.
fn prototype_of(vm: &mut Vm, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    let instance = vm.own_property(vm.realm.globals, atom).unwrap();
    vm.heap_reads().object(instance).unwrap().proto()
}


/// Stable facts change while compiled bodies hold them: a prototype's value, written by a
/// callee in the middle of a hot loop that read it as a constant, and a method name a cache
/// first names after a loop stored that name directly. Each mode computes the same values.
#[test]
fn stable_facts_changed_mid_run_leave_compiled_bodies_with_exact_results() {
    let source = r#"
        var C = function () {}; C.prototype.k = 1; var c = new C();
        function bump() { C.prototype.k = C.prototype.k + 1; }
        function read(n) { var s = 0; for (var i = 0; i < n; i++) { s = (s + c.k) | 0; if (i === 50) bump(); } return s; }
        var reads = 0; for (var j = 0; j < 400; j++) reads = (reads + read(100)) | 0;
        var o = { a: 0, b: 0 };
        function store(x) { for (var i = 0; i < 20; i++) { o.a = x + i; } return o.a; }
        var stores = 0; for (var j = 0; j < 400; j++) stores = (stores + store(j)) | 0;
        var named = { a() { return 7; } }; var calls = 0;
        for (var j = 0; j < 50; j++) calls += named.a();
        for (var j = 0; j < 400; j++) stores = (stores + store(j)) | 0;
        globalThis.answer = [reads, stores, calls, C.prototype.k, o.a].join(",");
    "#;
    let program = quench_runtime::Engine::specialize(source, "stable-facts-mid-run.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(mode);
        vm.programs.enable_js_lane_methods();
        quench_runtime::test_support::execute(&mut vm, &program).unwrap();
        let answer = vm.intern_atom("answer");
        let value = vm.own_property(vm.realm.globals, answer).unwrap();
        answers.push(vm.heap_reads().string(value).unwrap().to_string());
    }
    assert_eq!(
        answers[0], answers[1],
        "interpreted and compiled runs agree"
    );
}


/// The first Script of `global_bindings_changed_under_compiled_bodies_read_as_the_interpreter_reads`.
const GLOBAL_FACTS_FIRST: &str = r#"
        var total = 0;
        function f1(x) { return x + 1; }
        function useF(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + f1(i)) | 0; return s; }
        for (var k = 0; k < 3000; k++) total = (total + useF(4)) | 0;
        f1 = function (x) { return x * 2; };
        for (var k = 0; k < 300; k++) total = (total + useF(4)) | 0;
        var ONCE = 5;
        function useOnce(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + ONCE) | 0; return s; }
        for (var k = 0; k < 3000; k++) total = (total + useOnce(3)) | 0;
        ONCE = 6;
        for (var k = 0; k < 300; k++) total = (total + useOnce(3)) | 0;
        globalThis.CFG = { m: 3 };
        function useCfg(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + CFG.m) | 0; return s; }
        for (var k = 0; k < 3000; k++) total = (total + useCfg(3)) | 0;
        Object.defineProperty(globalThis, "CFG", { value: { m: 10 }, writable: true, configurable: true });
        for (var k = 0; k < 300; k++) total = (total + useCfg(3)) | 0;
        Object.defineProperty(globalThis, "CFG", { get() { return { m: 100 }; }, configurable: true });
        for (var k = 0; k < 300; k++) total = (total + useCfg(3)) | 0;
        var G = 1;
        function writeInside(n) { var s = 0; for (var i = 0; i < n; i++) { s = (s + G) | 0; if (i == 2) G = G + 1; } return s; }
        for (var k = 0; k < 3000; k++) total = (total + writeInside(4)) | 0;
        var H = 1;
        function bumpH() { H = H + 1; }
        function readAround(n) { var s = 0; for (var i = 0; i < n; i++) { s = (s + H) | 0; if (i == 1) bumpH(); s = (s + H) | 0; } return s; }
        for (var k = 0; k < 3000; k++) total = (total + readAround(3)) | 0;
        globalThis.T = 1;
        function readT(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + T) | 0; return s; }
        for (var k = 0; k < 3000; k++) total = (total + readT(2)) | 0;
        delete globalThis.CFG;
        try { useCfg(1); } catch (e) { total += 7; }
        globalThis.answer = String(total);
    "#;

/// Its later Scripts.
const GLOBAL_FACTS_LATER: [&str; 3] = [
    "let T = 20; var a2 = 0; for (var k = 0; k < 3000; k++) a2 = (a2 + readT(2)) | 0; answer += ',' + a2;",
    "let M = 1; function readM(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + M) | 0; return s; } \
     var a3 = 0; for (var k = 0; k < 3000; k++) a3 = (a3 + readM(2)) | 0; answer += ',' + a3;",
    "M = 5; var a4 = 0; for (var k = 0; k < 3000; k++) a4 = (a4 + readM(2)) | 0; answer += ',' + a4;",
];

/// Global bindings that hot loops read change under the compiled bodies that folded them: a
/// top-level function reassigned, a var written once and again, a property redefined as data
/// and as an accessor, written inside the loop and by a callee between two reads, deleted; a
/// later Script's lexical declaration shadowing a property, and a lexical binding assigned.
/// The values are Node's.
#[test]
fn global_bindings_changed_under_compiled_bodies_read_as_the_interpreter_reads() {
    let program =
        quench_runtime::Engine::specialize(GLOBAL_FACTS_FIRST, "global-facts.js").unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(mode);
        vm.programs.enable_js_lane_methods();
        quench_runtime::test_support::execute(&mut vm, &program).unwrap();
        for (index, source) in GLOBAL_FACTS_LATER.iter().enumerate() {
            vm.eval_script_source(&program, source, &format!("global-facts-{index}.js"))
                .unwrap();
        }
        let answer = vm.intern_atom("answer");
        let value = vm.own_property(vm.realm.globals, answer).unwrap();
        assert_eq!(
            vm.heap_reads().string(value).unwrap().to_string(),
            "45243007,120000,6000,30000",
            "{mode:?}"
        );
    }
}
/// The id of the function named `name` in `program`.
fn function_named_id(program: &quench_runtime::ResidualProgram, name: &str) -> u32 {
    program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap() as u32
}

