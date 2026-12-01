use super::*;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
mod diamond_branches;
mod select_factoring;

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
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature
        .params
        .extend([ir::AbiParam::new(ir::types::I64); 5]);
    signature.returns.push(ir::AbiParam::new(ir::types::I64));
    let mut function = ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let x = if x_type == ir::types::I64 {
        args[1]
    } else {
        builder.ins().ireduce(x_type, args[1])
    };
    let y = if y_type == ir::types::I64 {
        args[2]
    } else {
        builder.ins().ireduce(y_type, args[2])
    };
    let yes = if decode {
        builder
            .ins()
            .iconst(ir::types::I64, crate::Value::TRUE.to_bits() as i64)
    } else {
        args[3]
    };
    let no = if decode {
        builder
            .ins()
            .iconst(ir::types::I64, crate::Value::FALSE.to_bits() as i64)
    } else {
        args[4]
    };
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
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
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
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature
        .params
        .extend([ir::AbiParam::new(ir::types::I64); 4]);
    signature.returns.push(ir::AbiParam::new(ir::types::I64));
    let mut function = ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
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
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}
