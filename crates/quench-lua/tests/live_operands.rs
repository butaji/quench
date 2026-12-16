//! Projecting block inputs must preserve the proofs used by interpreter rows.
use quench_lua::compiler;
use quench_runtime::staged::int32_facts::Demand;
use quench_runtime::staged::meaning_facts::reads_operator_operands;
use quench_runtime::staged::region_facts::RegionFacts;
use quench_runtime::staged::{Constant, DecodeContext};

fn compare_lua(source: &str) {
    compare(&compiler::compile_chunk(source.as_bytes(), "live.lua").unwrap());
}

fn compare(program: &quench_runtime::ResidualProgram) {
    let function = program.function(0);
    let code = function.instructions().collect::<Vec<_>>();
    let masks = program.register_root_masks(0).unwrap();
    let constants = |i| Constant::from_pool(program, i);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::EMPTY
    };
    for speculate in [false, true] {
        let solve =
            |demand| RegionFacts::solve_open((function, 0), context, &code, speculate, demand);
        let (full, placements) = solve(Demand::Frame);
        let (live, projected) = solve(Demand::LiveOperands(masks));
        for (pc, &instruction) in code.iter().enumerate() {
            assert_eq!(full.reaches(pc), live.reaches(pc), "reachability at {pc}");
            assert_eq!(placements.at(0, pc as u32), projected.at(0, pc as u32));
            if reads_operator_operands(instruction) {
                for operand in [instruction.operand_b(), instruction.operand_c()] {
                    if let Some(reg) = operand.register_index() {
                        let proof = |facts: &RegionFacts| {
                            facts.int32(pc, reg.index()).map(|fact| fact.dependency())
                        };
                        assert_eq!(proof(&full), proof(&live), "pc {pc}, register {reg:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn live_after_branch_across_page_and_mask_boundaries() {
    for count in [1, 7, 8, 9, 63, 64, 65, 127, 128, 129] {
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
        "let n = 0; for (let i = 2; i <= limit; i++) n = n + 1; use(n);",
    ] {
        compare(&quench_runtime::Engine::specialize(source, "live.js").unwrap());
    }
}
