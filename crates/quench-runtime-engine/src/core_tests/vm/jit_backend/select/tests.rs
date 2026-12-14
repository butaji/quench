use cranelift_frontend::FunctionBuilder;
use super::*;
// The cranelift names the runtime's `select` imports for its tests.
use cranelift_codegen::ir::{self, InstBuilder};
use quench_emit::FunctionBuilderContext;
mod diamond_branches;
mod select_factoring;
mod short_circuit;

enum Operation {
    Bitwise,
    RepresentedBitwise,
    CompareSelect,
    DeadCompareSelect,
    LiveCompareSelect,
    AliasLiveCompareSelect,
    NumericConversion,
    Division,
    Load,
    DeadLoad,
    DeadAtomic,
    DeadConversion,
    DeadCall,
}

fn nested_select_fixture(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    x_type: ir::Type,
    y_type: ir::Type,
    decode: bool,
) -> ir::Function {
    let mut function = i64_fixture_function(isa, 5);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let args = enter_entry_block(&mut builder);
    let x = operand_of_type(&mut builder, x_type, args[1]);
    let y = operand_of_type(&mut builder, y_type, args[2]);
    let yes = decoded_constant_or(&mut builder, decode, quench_runtime::Value::TRUE, args[3]);
    let no = decoded_constant_or(&mut builder, decode, quench_runtime::Value::FALSE, args[4]);
    let left = builder.ins().select(x, yes, no);
    let right = builder.ins().select(y, yes, no);
    let selected = builder.ins().select(args[0], left, right);
    let result = if decode {
        let predicate = builder
            .ins()
            .icmp(ir::condcodes::IntCC::Equal, selected, yes);
        builder.ins().uextend(ir::types::I64, predicate)
    } else {
        selected
    };
    builder.ins().return_(&[result]);
    finish_fixture(builder, isa);
    function
}

/// An i64-parameter function with `params` parameters and one i64 result.
fn i64_fixture_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    params: usize,
) -> ir::Function {
    let mut signature = ir::Signature::new(isa.default_call_conv());
    for _ in 0..params {
        signature.params.push(ir::AbiParam::new(ir::types::I64));
    }
    signature.returns.push(ir::AbiParam::new(ir::types::I64));
    ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature)
}

/// A function with the given parameter types and one result type.
fn typed_fixture_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    params: &[ir::Type],
    result: ir::Type,
) -> ir::Function {
    let mut signature = ir::Signature::new(isa.default_call_conv());
    for ty in params {
        signature.params.push(ir::AbiParam::new(*ty));
    }
    signature.returns.push(ir::AbiParam::new(result));
    ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature)
}

/// Opens the function's entry block and returns its parameters.
fn enter_entry_block(builder: &mut FunctionBuilder) -> Vec<ir::Value> {
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.block_params(entry).to_vec()
}

/// The parameter `value` narrowed to `ty` when `ty` is not i64.
fn operand_of_type(builder: &mut FunctionBuilder, ty: ir::Type, value: ir::Value) -> ir::Value {
    if ty == ir::types::I64 {
        value
    } else {
        builder.ins().ireduce(ty, value)
    }
}

/// The value `decoded` as an i64 constant when decoding, else the parameter `fallback`.
fn decoded_constant_or(
    builder: &mut FunctionBuilder,
    decode: bool,
    decoded: quench_runtime::Value,
    fallback: ir::Value,
) -> ir::Value {
    if decode {
        builder
            .ins()
            .iconst(ir::types::I64, decoded.to_bits() as i64)
    } else {
        fallback
    }
}

fn finish_fixture(mut builder: FunctionBuilder, isa: &dyn cranelift_codegen::isa::TargetIsa) {
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
}

// Pack both operand orders into independent bytes so each comparison's
// canonical result and the arbitrary unselected byte remain observable.
fn complement_select_fixture(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
    cc: ir::condcodes::IntCC,
    mismatched: bool,
) -> ir::Function {
    use ir::condcodes::CondCode;
    let mut function = i64_fixture_function(isa, 4);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let args = enter_entry_block(&mut builder);
    let mut values = [args[0], args[1], args[2]];
    if ty != ir::types::I64 {
        for value in &mut values {
            *value = builder.ins().ireduce(ty, *value);
        }
    }
    let other = builder.ins().ireduce(ir::types::I8, args[3]);
    let condition = builder.ins().icmp(cc, values[0], values[1]);
    let opposite = builder.ins().icmp(
        cc.complement(),
        values[0],
        values[if mismatched { 2 } else { 1 }],
    );
    let left = builder.ins().select(condition, other, opposite);
    let right = builder.ins().select(condition, opposite, other);
    let left = builder.ins().uextend(ir::types::I64, left);
    let right = builder.ins().uextend(ir::types::I64, right);
    let right = builder.ins().ishl_imm_u(right, ir::types::I8.bits() as i64);
    let packed = builder.ins().bor(left, right);
    builder.ins().return_(&[packed]);
    finish_fixture(builder, isa);
    function
}
