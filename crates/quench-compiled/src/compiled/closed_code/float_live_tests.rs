use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use cranelift_codegen::flowgraph::ControlFlowGraph;
use quench_runtime::bitset::BitSet;

use crate::compiled::closed_code::float_live::*;
use cranelift_codegen::ir::{AbiParam, InstBuilder};

/// `f(x: f64)`: calls `plain` while `x` is live, then (where `other_outlives`) `other` while it is live, then
/// `plain` once it is dead. The module, `plain` and its calls in order.
fn function(other_outlives: bool) -> (ir::Function, ir::FuncRef, Vec<ir::Inst>) {
    let mut signature = ir::Signature::new(cranelift_codegen::isa::CallConv::SystemV);
    signature.params.push(AbiParam::new(types::F64));
    signature.returns.push(AbiParam::new(types::F64));
    let mut function = ir::Function::with_name_signature(ir::UserFuncName::default(), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let (plain, other) = (import(&mut builder, 0), import(&mut builder, 1));
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let x = builder.block_params(entry)[0];
    let first = builder.ins().call(plain, &[]);
    if other_outlives {
        builder.ins().call(other, &[]);
    }
    builder.ins().fadd(x, x);
    let last = builder.ins().call(plain, &[]);
    let zero = builder.ins().f64const(0.0);
    builder.ins().return_(&[zero]);
    builder.seal_all_blocks();
    builder.finalize(
        quench_runtime::vm::jit_backend::target_isa()
            .unwrap()
            .frontend_config(),
    );
    (function, plain, vec![first, last])
}

/// A reference to declaration `index`, a function of no parameters.
fn import(builder: &mut FunctionBuilder<'_>, index: u32) -> ir::FuncRef {
    let signature = builder.import_signature(ir::Signature::new(
        cranelift_codegen::isa::CallConv::SystemV,
    ));
    let name = builder
        .func
        .declare_imported_user_function(ir::UserExternalName::new(0, index));
    builder.import_function(ir::ExtFuncData {
        name: ir::ExternalName::user(name),
        signature,
        colocated: true,
        patchable: false,
    })
}

#[test]
fn a_call_keeps_the_floats_it_alone_outlives() {
    let (function, plain, calls) = function(false);
    assert_eq!(outlived_calls(&function, plain), vec![calls[0]]);
}

#[test]
fn a_float_another_call_outlives_spills_anyway() {
    let (function, plain, _) = function(true);
    assert_eq!(outlived_calls(&function, plain), Vec::new());
}
