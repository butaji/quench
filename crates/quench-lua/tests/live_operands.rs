//! Projecting block inputs must preserve the proofs used by interpreter rows.
use quench_lua::compiler;
use quench_runtime::staged::int32_facts::Demand;
use quench_runtime::staged::meaning_facts::reads_operator_operands;
use quench_runtime::staged::region_facts::{OPERAND_KINDS, RegionFacts, has_allocation};
use quench_runtime::staged::{Constant, DecodeContext};

fn compare_lua(source: &str) {
    compare(&compiler::compile_chunk(source.as_bytes(), "live.lua").unwrap());
}

/// Whether a permanent proof joined a reactive group during the comparison.
fn compare(program: &quench_runtime::ResidualProgram) -> bool {
    let mut grouped_static = false;
    let function = program.function(0);
    let code = function.instructions().collect::<Vec<_>>();
    let masks = program.register_root_masks(0).unwrap();
    let constants = |i| Constant::from_pool(program, i);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::EMPTY
    };
    let allocations = has_allocation(&code);
    let whole = allocations || !function.handlers.is_empty();
    for speculate in [false, true] {
        let solve =
            |demand| RegionFacts::solve_open((function, 0), context, &code, speculate, demand);
        let (full, placements) = solve(Demand::Frame);
        let (live, projected) = solve(Demand::LiveOperands(masks));
        let (reactive, grouped) = solve(Demand::ReactiveOperands(masks));
        assert_eq!(projected, grouped);
        for projection in [&live, &reactive] {
            check_retirement(projection, &code, usize::from(function.registers));
        }
        check_region(&live, &reactive, &code, whole);
        let independent = !speculate || allocations;
        for (pc, &instruction) in code.iter().enumerate() {
            assert_eq!(full.reaches(pc), live.reaches(pc), "reachability at {pc}");
            assert_eq!(placements.at(0, pc as u32), projected.at(0, pc as u32));
            if reads_operator_operands(instruction) {
                for operand in [instruction.operand_b(), instruction.operand_c()] {
                    if let Some(reg) = operand.register_index() {
                        grouped_static |= compare_operand(
                            [&full, &live, &reactive], pc, reg.index(), independent,
                        );
                    }
                }
            }
        }
    }
    grouped_static
}

/// Output-only blocks may be absent from the operand region. These
/// fixtures have no independent setup prefix. Retained points must
/// still be reachable, even beyond the last operator.
fn check_region(
    live: &RegionFacts,
    reactive: &RegionFacts,
    code: &[quench_runtime::bytecode::WideInstruction],
    whole: bool,
) {
    let last = code.iter().copied().rposition(reads_operator_operands);
    for pc in 0..code.len() {
        if whole || last.is_none_or(|end| pc <= end) || reactive.reaches(pc) {
            assert_eq!(live.reaches(pc), reactive.reaches(pc), "reactive reachability at {pc}");
        }
    }
}

/// The published retirement set must match the stamped reads, even if the
/// permanent subset is empty or a wide row uses the same register twice.
fn check_retirement(
    facts: &RegionFacts,
    code: &[quench_runtime::bytecode::WideInstruction],
    width: usize,
) {
    use quench_runtime::bitset::BitSet;
    let permitted = BitSet::from_fn(width, |r| r % 5 != 3);
    let mut expected = BitSet::new(width);
    for (pc, &row) in code.iter().enumerate() {
        for r in 0..width {
            let Some(proof) = facts.int32(pc, r) else { continue };
            assert!(reads_operator_operands(row));
            assert!([row.operand_b(), row.operand_c()].iter()
                .any(|op| op.register_index().is_some_and(|reg| reg.index() == r)));
            if permitted.contains(r) && proof.dependency() == OPERAND_KINDS {
                expected.insert(r);
            }
        }
    }
    let actual = facts.speculative_registers(&permitted).unwrap_or_else(|| BitSet::new(width));
    assert_eq!(actual, expected);
}

fn compare_operand(
    regions: [&RegionFacts; 3],
    pc: usize,
    register: usize,
    independent: bool,
) -> bool {
    let [full, live, reactive] =
        regions.map(|facts| facts.int32(pc, register).map(|fact| fact.dependency()));
    assert_eq!(full, live, "pc {pc}, register {register}");
    assert_eq!(live.is_some(), reactive.is_some());
    // Grouping can add a dependency, never discharge one.
    if independent || live == Some(OPERAND_KINDS) {
        assert_eq!(live, reactive);
    }
    live != reactive
}

#[test]
fn live_after_branch_across_page_and_mask_boundaries() {
    for count in [1, 7, 8, 9, 30, 31, 32, 33, 63, 64, 65, 127, 128, 129] {
        let locals = (0..count)
            .map(|i| format!("local x{i} = {i}\n"))
            .collect::<String>();
        // A later read keeps the branch result live even across intervening writes.
        compare_lua(&format!(
            "{locals} local v = 1 if condition then v = incoming end
             local tmp = x0 + 2 return v + tmp + x{}",
            count - 1
        ));
    }
}

#[test]
fn backedges_carry_later_reads_and_escaping_allocations() {
    for source in [
        "local n = 0 for i = 1, limit do n = n + 1 end return n + 3",
        "local x = 1 while condition do use(x + 2) x = incoming end return x",
        "local a = {} if condition then a = {} end local x = 1 use(a) return x + 1",
        "local n = 0 for j = 1, bound do local x = 0
         for i = 2, limit do x = x + 1 end n = n + x end return n",
    ] {
        compare_lua(source);
    }
}

#[test]
fn js_branch_and_loop_inputs_preserve_proof_dependencies() {
    for source in [
        "let n = 1; if (condition) n = incoming; use(n + 1);",
        "let x = 0; while (condition) { use(x + 1); x = incoming; }",
        "let holder = {}; for (let i = 0; i < limit; i++) holder.x = i + 1; use(holder);",
        "let n = 0; for (let i = 2; i <= limit; i++) n = n + 1; use(n);",
    ] {
        compare(&quench_runtime::Engine::specialize(source, "live.js").unwrap());
    }
}

#[test]
fn mixed_operands_share_one_retirement_without_placement_consumers() {
    let source = "for (let i = 0; i < limit; i++) { let j = 3; use(i + j); }";
    let program = quench_runtime::Engine::specialize(source, "group.js").unwrap();
    assert!(compare(&program));
}

#[test]
fn wide_reactive_loop_retires_only_its_reads() {
    let locals = (0..70).map(|i| format!("let x{i} = {i};")).collect::<String>();
    let args = (0..70).map(|i| format!("x{i}")).collect::<Vec<_>>().join(",");
    let source = format!("{locals} for (let i = 0; i < limit; i++) {{
        let j = 3; use(i + j, i + i);
    }} use({args});");
    let program = quench_runtime::Engine::specialize(&source, "wide.js").unwrap();
    assert!(program.function(0).registers > 64);
    assert!(compare(&program));
}
