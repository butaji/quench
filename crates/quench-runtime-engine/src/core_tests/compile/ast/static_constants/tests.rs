use crate::ext_traits::*;
use quench_runtime::Engine;
use quench_runtime::bytecode::Op;
use quench_runtime::test_host::TestHost;
use quench_runtime::vm::Vm;
use std::{cell::RefCell, rc::Rc};

/// What `source` prints, the same interpreted and compiled.
fn answer(source: &str) -> String {
    let program = Engine::specialize(source, "static-constants.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        answers.push(output.borrow().join(","));
    }
    assert_eq!(answers[0], answers[1], "{source}");
    answers.swap_remove(0)
}

#[test]
fn static_const_reads_fold_at_parse() {
    let source = "{ const A = 1 << 4; const B = A * 2; print(B + A); }";
    assert_eq!(answer(source), "48");
    let program = Engine::specialize(source, "static-constants.js").unwrap();
    assert!(
        program.functions[0]
            .instructions()
            .all(|instruction| instruction.op() != Op::Binary),
        "{}",
        program.disassemble()
    );
}

/// Each `source` prints its `expected` answer, interpreted and compiled alike.
fn assert_answers(cases: &[(&str, &str)]) {
    for &(source, expected) in cases {
        assert_eq!(answer(source), expected, "{source}");
    }
}

#[test]
fn static_const_folding_keeps_scoping_and_temporal_dead_zones() {
    assert_answers(&[
        // A case entered past the declaration reads the binding uninitialized.
        (
            "function f(v){ switch(v){ case 0: const x = 1; case 1: return x + 1; } } \
          try { f(1); print(0) } catch (e) { print(e instanceof ReferenceError ? 1 : 2) }",
            "1",
        ),
        (
            "function f(){ const x = 1; try { { const r = x + 1; const x = 2; return r } } \
          catch (e) { return e instanceof ReferenceError ? 7 : 8 } } print(f());",
            "7",
        ),
        (
            "function f(){ const x = 1; with ({ x: 5 }) { return x + 1 } } print(f());",
            "6",
        ),
        (
            "function f(){ let s = 0; for (let i = 0; i < 3; i++) { const k = 2; s += k * i } return s } print(f());",
            "6",
        ),
        (
            "function f(){ const s = 'a' + 'b'; const t = s + 'c'; return t === 'abc' ? 1 : 0 } print(f());",
            "1",
        ),
        (
            "function f(){ const x = 3; return eval('x') * 2 } print(f());",
            "6",
        ),
    ]);
}

#[test]
fn static_const_folding_keeps_literal_singleton_reads() {
    assert_answers(&[
        // Literal singletons: a hoisted closure reads the binding before its declaration
        // ran, a later one the literal; reassigned, shadowed or evaled names stay reads.
        (
            "function f(){ function e(){ return X } var a = e(); var X = 4; var g = function(){ return X + 1 }; \
          return [a, e(), g()].join() } print(f() + f());",
            ",4,5,4,5",
        ),
        (
            "function f(){ var Z = 1; Z = 2; var Q = 3; return function(){ return Z + function(Q){ return Q }(9) }() } print(f());",
            "11",
        ),
        (
            "function f(){ var Y = 1; return function(){ return eval('var Y = 7'), Y }() } print(f());",
            "7",
        ),
    ]);
}
