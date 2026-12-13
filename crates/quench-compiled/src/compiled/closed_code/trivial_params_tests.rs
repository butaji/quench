use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use cranelift_codegen::entity::SecondaryMap;
use cranelift_codegen::ir::BlockArg;

use crate::compiled::closed_code::trivial_params::*;
use cranelift_codegen::ir::{AbiParam, InstBuilder};

/// `f(x, y)`: a loop whose header takes `x` on entry and, on its back edge, itself or (where `changes`) `y`;
/// it returns what the header holds.
fn looping(changes: bool) -> ir::Function {
    let mut signature = ir::Signature::new(cranelift_codegen::isa::CallConv::SystemV);
    signature
        .params
        .extend([AbiParam::new(types::I64), AbiParam::new(types::I64)]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut function = ir::Function::with_name_signature(ir::UserFuncName::default(), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let [entry, header, back, exit] = [(); 4].map(|_| builder.create_block());
    builder.append_block_params_for_function_params(entry);
    let held = builder.append_block_param(header, types::I64);
    builder.switch_to_block(entry);
    let [x, y] = [0, 1].map(|at| builder.block_params(entry)[at]);
    builder.ins().jump(header, &[x.into()]);
    builder.switch_to_block(header);
    builder.ins().brif(y, back, &[], exit, &[]);
    builder.switch_to_block(back);
    builder
        .ins()
        .jump(header, &[if changes { y } else { held }.into()]);
    builder.switch_to_block(exit);
    builder.ins().return_(&[held]);
    builder.seal_all_blocks();
    builder.finalize(
        quench_runtime::vm::jit_backend::target_isa()
            .unwrap()
            .frontend_config(),
    );
    function
}

#[test]
fn a_value_the_loop_never_changes_leaves_its_header() {
    let mut function = looping(false);
    remove_trivial_params(&mut function);
    let header = function.layout.blocks().nth(1).unwrap();
    assert!(function.dfg.block_params(header).is_empty());
}

#[test]
fn a_value_the_loop_changes_stays_a_parameter() {
    let mut function = looping(true);
    remove_trivial_params(&mut function);
    let header = function.layout.blocks().nth(1).unwrap();
    assert_eq!(function.dfg.block_params(header).len(), 1);
}
