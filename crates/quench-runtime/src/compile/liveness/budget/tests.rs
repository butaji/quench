use super::{STRAIGHT_LINE_LIMIT, admits};
use crate::bytecode::{Instr, Op};
use crate::compile::MethodSiteSpec;
use crate::compile::liveness::RegisterMasks;
use crate::test_host::TestHost;
use crate::vm::Vm;
use crate::{Engine, ResidualProgram};
use std::{cell::RefCell, rc::Rc};

/// A program whose root function runs `length` no-ops, optionally one jump, then returns.
fn program_of(length: usize, jump: Option<(usize, u32)>) -> ResidualProgram {
    let mut program = Engine::specialize_unspecialized("", "budget.js").unwrap();
    let function = &mut program.functions[0];
    let mut code = vec![
        Instr::new(
            Op::Nop,
            0,
            0,
            0,
            0
        );
        length
    ];
    if let Some((pc, target)) = jump {
        code[pc] = Instr::new(
            Op::Jump,
            0,
            0,
            0,
            target,
        );
    }
    code.push(Instr::new(
        Op::Return,
        0,
        0,
        0,
        0,
    ));
    function.code = code;
    function.registers = 4;
    program
}

#[test]
fn a_long_body_without_a_backward_jump_is_over_budget() {
    assert!(admits(
        &program_of(STRAIGHT_LINE_LIMIT - 1, None).functions[0]
    ));
    assert!(!admits(
        &program_of(STRAIGHT_LINE_LIMIT + 1, None).functions[0]
    ));
    assert!(
        !admits(&program_of(STRAIGHT_LINE_LIMIT + 1, Some((0, 2))).functions[0]),
        "a forward jump is not a loop"
    );
}

#[test]
fn a_long_looping_body_stays_in_budget() {
    assert!(admits(
        &program_of(STRAIGHT_LINE_LIMIT + 1, Some((STRAIGHT_LINE_LIMIT, 1))).functions[0]
    ));
}

#[test]
fn over_budget_root_maps_are_conservative_and_transfers_decline() {
    let program = program_of(STRAIGHT_LINE_LIMIT + 1, None);
    let function = &program.functions[0];
    assert!(super::super::transfers(function, &[] as &[MethodSiteSpec], &[], &[]).is_none());
    let masks = RegisterMasks::of(function, &[] as &[MethodSiteSpec], &[], &[]).unwrap();
    assert!(masks.get(0).is_none() && masks.live_at(0, 0).is_none());
}

fn run(source: &str) -> Vec<String> {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "budget-run.js").unwrap())
        .unwrap();

    output.borrow().clone()
}

#[test]
fn long_functions_run_the_same_over_and_within_budget() {
    // A straight-line body past the budget and the same body in a loop (inside it), each
    // doing calls and copies between temporaries, compute what the plain arithmetic does.
    let rounds = 2000;
    let long: String = (0..rounds)
        .map(|i| format!("t = o.f({i}, a); a = t + {i}; b = a - t; "))
        .collect();
    let source = format!(
        "const o = {{ f(x, y) {{ return x ^ y; }} }};\
         function straight(a) {{ let t, b; {long} return a + b; }}\
         function looping(a) {{ let t, b; for (let k = 0; k < 2; k++) {{ {long} }} return a + b; }}\
         print(straight(1) + ',' + looping(1));"
    );
    let advance = |a: &mut i64, b: &mut i64| {
        for i in 0..rounds as i64 {
            let t = i ^ *a;
            *a = t + i;
            *b = *a - t;
        }
    };
    let (mut a, mut b) = (1i64, 0);
    advance(&mut a, &mut b);
    let straight = a + b;
    advance(&mut a, &mut b);
    assert_eq!(run(&source), [format!("{straight},{}", a + b)]);
}
