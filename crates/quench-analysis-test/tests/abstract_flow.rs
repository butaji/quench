//! The abstract solve (`staged::abstract_program`) derives a program's facts from its staged rows
//! alone: constants fold through the operator rows, a branch whose condition the rows decide sends
//! control along one edge only, loops settle, and a call returns what its callee does.

mod common;

use common::{returns, solved};
use quench_runtime::bytecode::{Atom, Register};
use quench_runtime::typed_ir::Lattice;

const R0: Register = Register::from_raw(0);

#[test]
fn constants_fold_through_the_operator_rows() {
    returns(
        "function seven() { let x = 3; let y = x + 4; return y | 0; } seven();",
        "seven",
        7,
    );
}

#[test]
fn a_decided_branch_sends_one_edge() {
    returns(
        "function five(c) { let x; if (1 < 2) { x = 5; } else { x = 6; } return x | 0; } five(0);",
        "five",
        5,
    );
}

#[test]
fn an_int32_add_runs_as_the_binary64_row_decodes_it() {
    returns(
        "function add() { let x = 3; return x + 4; } add();",
        "add",
        7,
    );
}

#[test]
fn a_bitwise_operand_truncates_through_the_stage() {
    returns(
        "function or() { let x = 7.5; return x | 0; } or();",
        "or",
        7,
    );
}

#[test]
fn a_loop_widens_to_its_fixpoint() {
    let solved = solved(
        "function count(n) { let s = 0; for (let i = 0; i < n; i++) { s = (s + 1) | 0; } return s; } count(9);",
        "count",
    );
    assert!(
        !solved.returned.value.word.is_bottom(),
        "the return is reached"
    );
    // The tail the compiler leaves after the last return is the one block no path reaches.
    let reached = solved
        .entries
        .iter()
        .filter(|entry| entry.is_some())
        .count();
    assert_eq!(
        reached + 1,
        solved.entries.len(),
        "every block but the dead tail is reached"
    );
}

#[test]
fn a_call_of_a_declared_function_returns_what_it_returns() {
    returns(
        "function nine() { function square(x) { return (x * x) | 0; } return square(3); } nine();",
        "nine",
        9,
    );
}

#[test]
fn a_call_of_a_closure_enters_the_function_its_site_makes() {
    returns(
        "function five() { const next = function (a) { return (a + 1) | 0; }; return next(4); } five();",
        "five",
        5,
    );
}

#[test]
fn an_if_else_if_else_chain_takes_its_decided_arm() {
    returns(
        "function chain() { let x; if (1 > 2) { x = 1; } else if (2 > 3) { x = 2; } else { x = 3; } return x | 0; } chain();",
        "chain",
        3,
    );
}

#[test]
fn a_while_loop_with_break_and_continue_leaves_a_constant_after_it() {
    returns(
        "function after_while(n) { let x = 0; let i = 0; while (i < n) { i = i + 1; if (i === 2) continue; if (i === 3) break; } x = 4; return x | 0; } after_while(9);",
        "after_while",
        4,
    );
}

#[test]
fn a_do_while_loop_with_break_and_continue_leaves_a_constant_after_it() {
    returns(
        "function after_do(n) { let i = 0; do { i = i + 1; if (i === 2) continue; if (i === 3) break; } while (i < n); let x = 5; return x | 0; } after_do(9);",
        "after_do",
        5,
    );
}

#[test]
fn a_for_loop_with_break_and_continue_leaves_a_constant_after_it() {
    returns(
        "function after_for(n) { let y = 0; for (let i = 0; i < n; i++) { if (i === 1) continue; if (i === 4) break; y = y + 1; } let x = 6; return x | 0; } after_for(9);",
        "after_for",
        6,
    );
}

#[test]
fn a_variable_assigned_after_a_loop_is_known_after_it() {
    returns(
        "function known(n) { let x = 0; for (let i = 0; i < n; i++) { x = (x + 1) | 0; } x = 7; return x | 0; } known(3);",
        "known",
        7,
    );
}

#[test]
fn a_dense_switch_takes_only_the_case_its_selector_names() {
    returns(
        "function dense() { let k = 2; let x = 0; switch (k) { case 0: x = 10; break; case 1: x = 11; break; case 2: x = 12; break; case 3: x = 14; break; default: x = 13; } return x | 0; } dense();",
        "dense",
        12,
    );
}

#[test]
fn a_sparse_switch_takes_only_the_case_its_selector_names() {
    returns(
        "function sparse() { let k = 100; let x = 0; switch (k) { case 1: x = 1; break; case 100: x = 2; break; case 5000: x = 3; break; default: x = 4; } return x | 0; } sparse();",
        "sparse",
        2,
    );
}

#[test]
fn a_logical_and_with_a_decided_falsy_left_operand_yields_it() {
    returns(
        "function and_short() { let a = 0; let r = a && 5; return r | 0; } and_short();",
        "and_short",
        0,
    );
}

#[test]
fn a_logical_or_with_a_decided_truthy_left_operand_yields_it() {
    returns(
        "function or_short() { let a = 4; let r = a || 5; return r | 0; } or_short();",
        "or_short",
        4,
    );
}

#[test]
fn a_nullish_coalescing_with_a_decided_non_nullish_left_operand_yields_it() {
    returns(
        "function nullish() { let a = 0; let r = a ?? 9; return r | 0; } nullish();",
        "nullish",
        0,
    );
}

#[test]
fn a_conditional_expression_takes_its_decided_branch() {
    returns(
        "function ternary() { let a = 3; let r = a > 2 ? 4 : 5; return r | 0; } ternary();",
        "ternary",
        4,
    );
}

#[test]
fn a_caught_throw_reaches_its_handler() {
    returns(
        "function caught() { let x = 0; try { throw 1; } catch (e) { x = 5; } return x | 0; } caught();",
        "caught",
        5,
    );
}

#[test]
fn a_finally_block_runs_after_its_try_block() {
    returns(
        "function finally_runs() { let x = 0; try { x = 1; } finally { x = 2; } return x | 0; } finally_runs();",
        "finally_runs",
        2,
    );
}

#[test]
fn a_labeled_break_leaves_nested_loops_to_the_code_after_them() {
    returns(
        "function labeled(n) { let x = 0; outer: for (let i = 0; i < n; i++) { for (let j = 0; j < n; j++) { if (j === 2) break outer; } } x = 6; return x | 0; } labeled(9);",
        "labeled",
        6,
    );
}

#[test]
fn an_early_return_inside_a_loop_is_the_only_return_reached() {
    returns(
        "function early() { for (let i = 0; i < 10; i++) { return 7 | 0; } return 8 | 0; } early();",
        "early",
        7,
    );
}

#[test]
fn solved_blocks_keep_the_branch_targets_used_for_emission() {
    let source = "function choose(x) { if (x) return 4; return 9; }";
    let program = quench_runtime::Engine::specialize(source, "abstract.js").unwrap();
    let function = program.function(common::named(&program, "choose"));
    let facts = solved(source, "choose");
    let starts = facts.leaders.iter().filter(|&pc| pc < facts.before.len());
    assert_eq!(starts.count(), facts.entries.len());
    assert!(facts.entries.len() > 1);
    for (pc, instruction) in function.instructions().enumerate() {
        let successors = quench_runtime::bytecode::instruction_successors(pc, instruction);
        if successors.as_slice() != [pc + 1] {
            assert!(facts.leaders.contains(pc + 1));
            assert!(successors.iter().all(|&to| facts.leaders.contains(to)));
        }
    }
}

#[test]
fn a_truncating_reader_requires_proven_int32_inputs() {
    use quench_runtime::staged::{Operation, demand};
    let source = "function fold(x, y) { return (x + y) | 0; }";
    let program = quench_runtime::Engine::specialize(source, "abstract.js").unwrap();
    let function = program.function(common::named(&program, "fold"));
    let code: Vec<_> = function.instructions().collect();
    let operation = |pc: usize| Operation::number_of(code[pc]);
    let demands = common::solved(source, "fold").demand;
    let solve = |known| demand::wraps(&code, usize::from(function.registers), operation, |_, _| known, &demands);
    let wrapped = solve(true);
    let sum = wrapped.wrapping_proofs().next().expect("a wrapping sum");
    let after = wrapped.reads_at(sum.pc() + 1).expect("the sum's successor");
    assert!(after.reads_low(code[sum.pc()].defined_register().unwrap()));
    assert!(!solve(false).wrapping_proofs().any(|proof| proof.pc() == sum.pc()));
}

#[test]
fn repeated_updates_to_a_returned_record_settle() {
    let step = common::solved_from_script(
        "function step(o) {
            if (o == null) return { x: 0, y: 0 };
            o.x += 3;
            o.y = o.y + 0.5;
            return o;
        }
        let o = null;
        for (let i = 0; i < 20; i = (i + 1) | 0) o = step(o);",
        "step",
    );
    assert!(!step.returned.value.word.is_bottom());
}

fn nil_jump(negated: bool, negate: bool) -> quench_runtime::staged::Operation<quench_runtime::staged::abstract_stage::AbstractValue, ()> {
    use quench_runtime::bytecode::Operand;
    use quench_runtime::staged::{Comparison, Operation};
    Operation::CompareJump {
        comparison: Comparison::ValueEquality { negated },
        left: Operand::register(R0),
        right: Operand::constant(0).unwrap(),
        negate,
    }
}

#[test]
fn a_known_function_never_takes_the_nil_edge() {
    use quench_runtime::staged::abstract_frame::{AbstractControl, AbstractFrame, Constants, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::staged::abstract_word::AbstractCond;
    use quench_runtime::staged::{self, Constant, Step};
    use quench_runtime::typed_ir::Type;
    use quench_runtime::{Value, ValueType};

    let mut stage = Abstract::default();
    let mut frame = AbstractFrame::new(1, Slot::ANY);
    frame.slots[0] = Slot::of_type(Type::language(ValueType::Function));
    frame.constants = Constants([Some(Constant::untyped(Value::UNDEFINED))].into());
    for (op, jump) in [(true, true), (true, false), (false, true), (false, false)] {
        let result = staged::step(&mut stage, &mut frame, nil_jump(op, jump));
        let Step::Control(AbstractControl::Branch(condition)) = result else {
            panic!("expected a branch");
        };
        assert_eq!(condition, if op == jump { AbstractCond::False } else { AbstractCond::True });
    }
}

#[test]
fn value_equality_excludes_only_the_tested_nil_on_the_unequal_edge() {
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Constants, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::staged::{self, Constant, Edge};
    use quench_runtime::typed_ir::Type;
    use quench_runtime::{Value, ValueType};

    let mut frame = AbstractFrame::new(1, Slot::ANY);
    let object = Type::language(ValueType::Object);
    let nil = Type::language(ValueType::Undefined);
    let mut stage = Abstract::default();
    let record = stage.allocate((0, 0), staged::Allocation::Empty);
    let method = stage.allocate((0, 1), staged::Allocation::Closure { function: 7 });
    let receiver = Slot { value: record, ty: object };
    stage.define(receiver, Atom::from_raw(0), Slot { value: method, ty: Type::language(ValueType::Function) });
    frame.slots[0] = Slot { value: record, ty: object.join(nil) };
    frame.constants = Constants([Some(Constant::untyped(Value::UNDEFINED))].into());
    let _ = staged::step(&mut stage, &mut frame, nil_jump(false, true));
    assert!(stage.take_released().is_empty());
    for (reg, ty, edge) in frame.refinements.clone() {
        if matches!(edge, Edge::Target) {
            frame.narrow(reg, ty);
        }
    }
    assert_eq!(frame.slots[0].ty, object);
}

#[test]
fn the_decoded_number_row_uses_only_the_proven_domain() {
    use quench_runtime::staged::numeric::{Domain, NumberOperation, Overflow};
    use quench_runtime::staged::{Operation, demand};
    let source = "function sum(x, y) { return (x + y) | 0; }";
    let program = quench_runtime::Engine::specialize(source, "abstract.js").unwrap();
    let sum = program.function(common::named(&program, "sum"))
        .instructions()
        .find_map(|row| Operation::number_of(row.split_return().0))
        .unwrap();
    let arithmetic = |op| match op {
        NumberOperation::Arithmetic(row) => (row.domain, row.overflow),
        _ => panic!("expected an arithmetic row"),
    };
    assert_eq!(arithmetic(sum.by_facts(|_| false, None)), (Domain::Float64, Overflow::Widen));
    assert_eq!(arithmetic(sum.by_facts(|_| true, None)), (Domain::Int32, Overflow::Exit));
    let function = program.function(common::named(&program, "sum"));
    let code: Vec<_> = function.instructions().collect();
    let demands = common::solved(source, "sum").demand;
    let wraps = demand::wraps(
        &code,
        usize::from(function.registers),
        |pc| Operation::number_of(code[pc]),
        |_, _| true,
        &demands,
    );
    let proof = wraps.wrapping_proofs().next().expect("the sum wraps");
    assert_eq!(arithmetic(sum.by_facts(|_| true, Some(proof))), (Domain::Int32, Overflow::Wrap));
}

#[test]
fn an_impossible_edge_cannot_erase_a_later_return_value() {
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::typed_ir::{IntRange, Type};
    use quench_runtime::ValueType;

    let mut frame = AbstractFrame::new(1, Slot::ANY);
    frame.slots[0] = Slot::of_type(Type::language(ValueType::Undefined));
    frame.narrow(R0, Type::language(ValueType::Undefined).complement_languages());
    let dead = frame.slots[0];
    let live = Slot::of_ints(IntRange::singleton(7));
    let mut stage = Abstract::default();
    assert_eq!(dead, Slot::UNSET);
    assert_eq!(dead.join(&mut stage, live), live);
    assert_eq!(live.join(&mut stage, dead), live);
}

#[test]
fn register_snapshots_isolate_writes_and_share_unchanged_pages() {
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    let mut left = AbstractFrame::new(33, Slot::ANY);
    let before = left.slots.clone();
    let mut right = left.clone();
    left.slots[0] = Slot::ANY;
    right.slots[32] = Slot::ANY;
    assert_eq!(before[0], Slot::UNSET);
    assert_eq!(left.slots[32], Slot::UNSET);
    assert!(std::ptr::eq(&left.slots[16], &right.slots[16]));
    assert!(left.join(&mut Abstract::default(), &right));
    assert_eq!(left.slots[0], Slot::ANY);
    assert_eq!(left.slots[32], Slot::ANY);
    assert_eq!(right.slots[0], Slot::UNSET);
    assert!(std::ptr::eq(&left.slots[16], &before[16]));
    assert_eq!(left.slots.iter().count(), 33);
    assert!(left.slots.get(33).is_none());
}

#[test]
fn zero_register_snapshots_are_empty() {
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
    let mut frame = AbstractFrame::new(0, Slot::ANY);
    frame.slots.fill(Slot::ANY);
    assert!(frame.slots.is_empty());
    assert_eq!(frame.slots.iter().count(), 0);
}

#[test]
fn edge_proofs_and_widening_rounds_are_local_to_their_source() {
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::staged::{Constant, DecodeContext, Edge, abstract_program};
    use quench_runtime::typed_ir::{IntRange, Reals, Type};

    let program = common::compile(
        "function count(n) { let i = 0; while (i < n) i = (i + 1) | 0; return i; }",
    );
    let index = common::named(&program, "count");
    let mut entry = AbstractFrame::entry(program.function(index), Slot::ANY);
    let constant = |i| Constant::from_pool(&program, i);
    let solve = |frame| {
        let mut functions = abstract_program::solve(
            &mut Abstract::default(),
            &program,
            DecodeContext { constant_at: Some(&constant), ..DecodeContext::of(&program) },
            (index as u32, frame),
        );
        functions[index].take().unwrap().entries
    };
    let expected = solve(entry.clone());
    entry.rounds = 101;
    entry.refinements.push((R0, Type::NEVER, Edge::Target));
    entry.bounds.push((R0, Reals::of_ints(IntRange { min: 2, max: 4 }), Edge::Following));
    let actual = solve(entry);
    assert!(actual.iter().flatten().any(|frame| frame.rounds > 0));
    for (clean, reached) in expected.iter().zip(&actual) {
        assert_eq!(clean, reached);
        if let (Some(clean), Some(reached)) = (clean, reached) {
            assert_eq!(clean.rounds, reached.rounds);
            assert!(reached.refinements.is_empty() && reached.bounds.is_empty());
        }
    }
}

#[test]
fn operand_proofs_agree_with_snapshots_on_call_free_arithmetic() {
    use quench_runtime::staged::{
        Constant, DecodeContext, int32_facts::Demand, region_facts::RegionFacts,
    };
    use quench_runtime::typed_ir::Type;

    let source = "function sum(n) {
        let x = 1;
        if (n) x = 3;
        for (let i = 0; i < n; ++i) x = (x + i) | 0;
        return x + 1;
    }";
    let (program, _, solved) = common::solve_program(source, Some("sum"));
    let index = common::named(&program, "sum");
    let function = program.function(index);
    let code = function.instructions().collect::<Vec<_>>();
    let constant_at = |i| Constant::from_pool(&program, i);
    let context = DecodeContext {
        constant_at: Some(&constant_at),
        ..DecodeContext::of(&program)
    };
    let (facts, _) = RegionFacts::solve_open(
        (function, index as u32),
        context,
        &code,
        false,
        Demand::Frame,
    );
    assert!(facts.has_int32());
    for (pc, snapshot) in solved[index].as_ref().unwrap().before.iter().enumerate() {
        assert_eq!(facts.reaches(pc), snapshot.is_some(), "pc {pc}");
        let Some(snapshot) = snapshot else { continue };
        for (reg, slot) in snapshot.slots.iter().enumerate() {
            let proved = slot.ty != Type::NEVER && slot.ty.is_subtype(Type::INT32);
            let folded = facts.int32(pc, reg).is_some();
            assert_eq!(folded, proved, "pc {pc}, register {reg}");
        }
    }
}

#[test]
fn handler_and_normal_edges_replace_a_wider_branch_batch() {
    returns(
        "function f(n) { switch (n) { case 1: case 2: return 7; case 3: return 7; }
         try { if (n) throw 7; return 7; } catch (x) { return x; } }",
        "f", 7,
    );
}
