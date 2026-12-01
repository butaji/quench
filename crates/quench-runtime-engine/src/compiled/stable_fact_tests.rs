//! Stable facts: what a lowering folds under code dependencies, and that changing one
//! retires the code that folded it.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The lane-body compilation of the named function of `source`, after it ran.
fn compiled_lane_body(source: &str, name: &str) -> (Vm, ResidualProgram, LaneMethod) {
    let program = quench_runtime::Engine::specialize(source, "stable-facts.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    vm.programs.enable_js_lane_methods();
    let function = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap();
    let method = vm
        .compile_lane_method(
            &program,
            function as u32,
            &|_, _| Vec::new(),
            &|_| (0, 0),
            Vec::new(),
            &[],
        )
        .unwrap();
    (vm, program, method)
}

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

#[test]
fn a_direct_store_holds_unnamed_method_atoms_until_a_cache_names_one() {
    let (mut vm, _program, method) = compiled_lane_body(
        "var o={a:1,b:2}; var owner={a(){return 1},m(){return 2}}; \
         function write(x){ for (var i=0;i<3;i++) { o.a = x; } } write(2); write(3);",
        "write",
    );
    let (a, m) = (vm.intern_atom("a"), vm.intern_atom("m"));
    assert_eq!(
        *method.stable.atoms,
        [a],
        "the store folds that no method cache names `a`"
    );
    let invalidation = method.invalidation.clone();
    let published = {
        let (mut facts, programs) = vm.fact_watch();
        programs.publish_lane_method(method, &mut facts)
    }
    .unwrap();
    let active = published.lease().unwrap();
    let owner_atom = vm.intern_atom("owner");
    let owner = vm.own_property(vm.realm.globals, owner_atom).unwrap();
    name_in_a_method_cache(&mut vm, owner, m);
    assert!(
        published.lease().is_some() && !invalidation.is_set(),
        "another name changes nothing"
    );
    name_in_a_method_cache(&mut vm, owner, a);
    assert!(
        published.lease().is_none(),
        "a cache naming `a` retires the code that stored it directly"
    );
    assert!(
        invalidation.is_set(),
        "a run inside it leaves at its next invalidation point"
    );
    drop(active);
}

#[test]
fn a_folded_prototype_value_retires_its_readers_when_it_changes() {
    let (mut vm, _program, method) = compiled_lane_body(
        "var C = function C(){ this.x = 1; }; C.prototype.k = 5; var c = new C(); \
         function read(){ var n = 0; for (var i = 0; i < 5; i++) { n = (n + c.k) | 0; } return n; } \
         for (var j = 0; j < 4; j++) read();",
        "read",
    );
    assert!(
        !method.stable.holders.is_empty(),
        "the inherited read takes the prototype's value as a constant"
    );
    let invalidation = method.invalidation.clone();
    let published = {
        let (mut facts, programs) = vm.fact_watch();
        programs.publish_lane_method(method, &mut facts)
    }
    .unwrap();
    let (instance_atom, k) = (vm.intern_atom("c"), vm.intern_atom("k"));
    let instance = vm.own_property(vm.realm.globals, instance_atom).unwrap();
    let prototype = vm.heap_reads().object(instance).unwrap().proto();
    let shape = vm.heap_reads().object(prototype).unwrap().shape();
    let slot = vm.shape_slot(shape, k).unwrap();
    vm.store_property_slot(prototype, slot, Value::integer(6));
    assert!(
        published.lease().is_none(),
        "the prototype's write retires the code that folded its value"
    );
    assert!(invalidation.is_set());
}

/// The prototype of the object the global `name` holds.
fn prototype_of(vm: &mut Vm, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    let instance = vm.own_property(vm.realm.globals, atom).unwrap();
    vm.heap_reads().object(instance).unwrap().proto()
}

/// A folded prototype value holds the chain it was read through, not every prototype: class setup
/// elsewhere (a new property on another prototype) leaves the code standing, and a layout change
/// of a prototype on its chain retires it.
#[test]
fn a_folded_prototype_value_survives_other_prototypes_and_retires_at_its_chain() {
    let (mut vm, _program, method) = compiled_lane_body(
        "var C = function C(){ this.x = 1; }; C.prototype.k = 5; var c = new C(); \
         var D = function D(){}; D.prototype.z = 1; var d = new D(); \
         function read(){ var n = 0; for (var i = 0; i < 5; i++) { n = (n + c.k) | 0; } return n; } \
         for (var j = 0; j < 4; j++) read();",
        "read",
    );
    assert!(
        !method.stable.chains.is_empty(),
        "the inherited read holds the chain it read the value through"
    );
    let invalidation = method.invalidation.clone();
    let published = {
        let (mut facts, programs) = vm.fact_watch();
        programs.publish_lane_method(method, &mut facts)
    }
    .unwrap();
    let other = prototype_of(&mut vm, "d");
    vm.mark_prototype(other);
    let w = vm.intern_atom("w");
    vm.set_property(other, w, Value::integer(2)).unwrap();
    assert!(
        published.lease().is_some() && !invalidation.is_set(),
        "another prototype's new property leaves the code"
    );
    let holder = prototype_of(&mut vm, "c");
    vm.set_property(holder, w, Value::integer(3)).unwrap();
    assert!(
        published.lease().is_none(),
        "a new property on its chain retires the code"
    );
    assert!(invalidation.is_set());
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

#[test]
fn a_folded_global_value_retires_its_readers_when_written_and_folds_no_more_once_mutable() {
    let source = "globalThis.K = { m: 3 }; \
        function read(){ var n = 0; for (var i = 0; i < 5; i++) { n = (n + K.m) | 0; } return n; } \
        for (var j = 0; j < 4; j++) read();";
    let (mut vm, program, method) = compiled_lane_body(source, "read");
    assert_eq!(
        method.stable.globals.len(),
        1,
        "the read takes the global's value as a constant"
    );
    let invalidation = method.invalidation.clone();
    let published = {
        let (mut facts, programs) = vm.fact_watch();
        programs.publish_lane_method(method, &mut facts)
    }
    .unwrap();
    let k = vm.intern_atom("K");
    let globals = vm.realm.globals;
    let slot = vm
        .shape_slot(vm.heap_reads().object(globals).unwrap().shape(), k)
        .unwrap();
    let value = vm.own_property(globals, k).unwrap();
    vm.store_property_slot(globals, slot, value);
    assert!(
        published.lease().is_none(),
        "the global's write retires the code that folded its value"
    );
    assert!(invalidation.is_set());
    let function = function_named_id(&program, "read");
    assert_eq!(
        compile_read(&mut vm, &program, function)
            .stable
            .globals
            .len(),
        1,
        "written once, the global still folds"
    );
    vm.store_property_slot(globals, slot, value);
    assert!(
        compile_read(&mut vm, &program, function)
            .stable
            .globals
            .is_empty(),
        "written twice, the global is read at run time"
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

/// Compiles the lane method of `program`'s function `function` against the current facts of `vm`.
fn compile_read(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    function: u32,
) -> LaneMethod {
    vm.compile_lane_method(
        program,
        function,
        &|_, _| Vec::new(),
        &|_| (0, 0),
        Vec::new(),
        &[],
    )
    .unwrap()
}
