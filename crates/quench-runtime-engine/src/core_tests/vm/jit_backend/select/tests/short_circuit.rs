//! Branch select lowering tests: short-circuit tests over total values merge into one test.

use cranelift_frontend::FunctionBuilder;
use super::*;

/// `if ((x & 5) != 0 || x == 2) r = r + 1; return r` with the `||` as two branches into the increment, the second
/// reached through a forwarding block and the fallthrough through another. `after_branches` merges the tests and predicates the increment; the function
/// still verifies and keeps no conditional branch.
#[test]
fn a_short_circuit_over_total_tests_becomes_one_select() {
    #[cfg(feature = "jit")]
    let publication = super::super::super::CodePublication::ExecutableMemory;
    #[cfg(not(feature = "jit"))]
    let publication = super::super::super::CodePublication::RelocatableObject;
    let isa = super::super::super::target_isa_for("speed", publication).unwrap();
    let mut function = short_circuit_function(&*isa);
    assert!(after_branches(&mut function));
    cranelift_codegen::verify_function(&function, &*isa).unwrap();
    let branches = function
        .layout
        .blocks()
        .filter_map(|block| function.layout.last_inst(block));
    assert!(
        branches
            .into_iter()
            .all(|inst| function.dfg.insts[inst].opcode() != ir::Opcode::Brif)
    );
}

/// A short circuit over two total tests: `x & 5` and then `x == 2` both branch to the `add` arm,
/// and the other path to `skip`, which passes `r` on. `join` merges the two arms.
fn short_circuit_function(isa: &dyn cranelift_codegen::isa::TargetIsa) -> ir::Function {
    let mut function =
        typed_fixture_function(isa, &[ir::types::I32, ir::types::I32], ir::types::I32);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let [entry, forward, second, add, skip, join] = [(); 6].map(|()| builder.create_block());
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(join, ir::types::I32);
    builder.switch_to_block(entry);
    let (x, r) = (
        builder.block_params(entry)[0],
        builder.block_params(entry)[1],
    );
    let masked = builder.ins().band_imm_u(x, 5);
    builder.ins().brif(masked, add, &[], forward, &[]);
    builder.switch_to_block(forward);
    builder.ins().jump(second, &[]);
    builder.switch_to_block(second);
    let two = builder.ins().icmp_imm_s(ir::condcodes::IntCC::Equal, x, 2);
    builder.ins().brif(two, add, &[], skip, &[]);
    builder.switch_to_block(skip);
    builder.ins().jump(join, &[r.into()]);
    builder.switch_to_block(add);
    let more = builder.ins().iadd_imm_s(r, 1);
    builder.ins().jump(join, &[more.into()]);
    builder.switch_to_block(join);
    let result = builder.block_params(join)[0];
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

/// A link that stores keeps its own branch: only total work is speculated.
#[test]
fn a_link_with_an_effect_stays_a_branch() {
    #[cfg(feature = "jit")]
    let publication = super::super::super::CodePublication::ExecutableMemory;
    #[cfg(not(feature = "jit"))]
    let publication = super::super::super::CodePublication::RelocatableObject;
    let isa = super::super::super::target_isa_for("speed", publication).unwrap();
    let mut function =
        typed_fixture_function(&*isa, &[ir::types::I64, ir::types::I64], ir::types::I64);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let [entry, second, add, join] = [(); 4].map(|()| builder.create_block());
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(join, ir::types::I64);
    builder.switch_to_block(entry);
    let (x, r) = (
        builder.block_params(entry)[0],
        builder.block_params(entry)[1],
    );
    builder.ins().brif(x, add, &[], second, &[]);
    builder.switch_to_block(second);
    let loaded = builder
        .ins()
        .load(ir::types::I64, ir::MemFlagsData::new(), r, 0);
    builder.ins().brif(loaded, add, &[], join, &[r.into()]);
    builder.switch_to_block(add);
    let more = builder.ins().iadd_imm_s(r, 1);
    builder.ins().jump(join, &[more.into()]);
    builder.switch_to_block(join);
    let result = builder.block_params(join)[0];
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    assert!(!after_branches(&mut function));
    cranelift_codegen::verify_function(&function, &*isa).unwrap();
}

/// `if ((x & 5) != 0 || x == 2) *p = x; return x`: the joined edge stores, so the merged test could not be predicated
/// and would still branch, costing more than the two tests. `after_branches` keeps both branches.
#[test]
fn a_short_circuit_that_would_still_branch_stays_two_tests() {
    #[cfg(feature = "jit")]
    let publication = super::super::super::CodePublication::ExecutableMemory;
    #[cfg(not(feature = "jit"))]
    let publication = super::super::super::CodePublication::RelocatableObject;
    let isa = super::super::super::target_isa_for("speed", publication).unwrap();
    let mut function =
        typed_fixture_function(&*isa, &[ir::types::I64, ir::types::I64], ir::types::I64);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let [entry, second, store, join] = [(); 4].map(|()| builder.create_block());
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let (x, p) = (
        builder.block_params(entry)[0],
        builder.block_params(entry)[1],
    );
    let masked = builder.ins().band_imm_u(x, 5);
    builder.ins().brif(masked, store, &[], second, &[]);
    builder.switch_to_block(second);
    let two = builder.ins().icmp_imm_s(ir::condcodes::IntCC::Equal, x, 2);
    builder.ins().brif(two, store, &[], join, &[]);
    builder.switch_to_block(store);
    builder.ins().store(ir::MemFlagsData::new(), x, p, 0);
    builder.ins().jump(join, &[]);
    builder.switch_to_block(join);
    builder.ins().return_(&[x]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    let before = function.display().to_string();
    assert!(!after_branches(&mut function));
    assert_eq!(function.display().to_string(), before);
}
