//! Differential checks for the open operand solver's entry point.
mod common;
use quench_runtime::Engine;
use quench_runtime::bytecode::Op;
use quench_runtime::staged::int32_facts::Demand;
use quench_runtime::staged::meaning_facts::reads_operator_operands;
use quench_runtime::staged::region_facts::RegionFacts;
use quench_runtime::staged::{Constant, DecodeContext};

fn compare(body: &str, skips_setup: bool) {
    let source = format!("(function work(f, a) {{ {body} }})(Number, 1);");
    let program = Engine::specialize_entry_script(&source, "work.js").unwrap();
    program.validate_unless_proven().unwrap();
    let index = common::named(&program, "work");
    let function = program.function(index);
    let code = function.lane_instructions();
    let masks = program.register_root_masks(index as u32).unwrap();
    let constant_at = |i| Constant::from_pool(&program, i);
    let context = DecodeContext {
        constant_at: Some(&constant_at),
        ..DecodeContext::EMPTY
    };
    let call = code.iter().position(|row| row.op() == Op::Call).unwrap();
    assert!(code.iter().copied().any(reads_operator_operands));
    for speculate in [false, true] {
        let solve = |demand| {
            RegionFacts::solve_open((function, index as u32), context, &code, speculate, demand).0
        };
        let full = solve(Demand::LiveOperands(masks));
        let reactive = solve(Demand::ReactiveOperands(masks));
        assert!(full.reaches(call));
        assert_eq!(reactive.reaches(call), !skips_setup, "{body}");
        for (pc, &row) in code.iter().enumerate() {
            if !reads_operator_operands(row) {
                continue;
            }
            assert_eq!(full.reaches(pc), reactive.reaches(pc), "pc {pc} in {body}");
            for r in 0..usize::from(function.registers) {
                assert_eq!(
                    full.int32(pc, r).is_some(),
                    reactive.int32(pc, r).is_some(),
                    "r{r} at pc {pc} in {body}"
                );
            }
        }
    }
}

#[test]
fn independent_setup_can_end_inside_a_block() {
    compare(
        "let n = f(a || 1); let x = 2; while (x < n) x++; return x + 2;",
        true,
    );
}

#[test]
fn live_constants_require_their_producers() {
    compare(
        "let x = 7; let n = f(a); let i = 2; while (i < n) i++; return x + i;",
        false,
    );
}

#[test]
fn a_branch_can_bypass_the_call() {
    compare(
        "if (a) { f(); a = 3; } let i = 2; while (i < a) i++; return i + 1;",
        false,
    );
}

#[test]
fn a_loop_can_reenter_setup() {
    compare("while (a) { f(); a = a - 1; } return a + 2;", false);
}

#[test]
fn an_earlier_operand_reader_still_needs_a_proof() {
    compare("let n = f(a + 2); while (n) n--; return n + 1;", false);
}

#[test]
fn an_open_call_result_never_inherits_an_integer_proof() {
    let source =
        "(function work(f) { let x = f(); let i = 4; while (x < i) i--; return x + 1; })(Number);";
    let program = Engine::specialize_entry_script(source, "call.js").unwrap();
    program.validate_unless_proven().unwrap();
    let index = common::named(&program, "work");
    let function = program.function(index);
    let code = function.lane_instructions();
    let masks = program.register_root_masks(index as u32).unwrap();
    let (facts, _) = RegionFacts::solve_open(
        (function, index as u32),
        DecodeContext::EMPTY,
        &code,
        true,
        Demand::ReactiveOperands(masks),
    );
    let pc = code
        .iter()
        .copied()
        .position(reads_operator_operands)
        .unwrap();
    let left = code[pc].operand_b().register_index().unwrap();
    assert!(!facts.reaches(0));
    assert!(facts.reaches(pc));
    assert!(facts.int32(pc, left.index()).is_none());
}
