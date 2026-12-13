//! Driver primitives for closed: the raw Cranelift builds its callers used to make themselves.

use super::*;

/// A new block whose parameters are one of each of `params`, in order.
pub fn block_with_params(builder: &mut FunctionBuilder<'_>, params: &[ir::Type]) -> ir::Block {
    let block = builder.create_block();
    for ty in params {
        builder.append_block_param(block, *ty);
    }
    block
}

/// A new block without parameters, not yet entered.
pub fn new_block(builder: &mut FunctionBuilder<'_>) -> ir::Block {
    builder.create_block()
}

/// Continues building at `block`.
pub fn enter_block(builder: &mut FunctionBuilder<'_>, block: ir::Block) {
    builder.switch_to_block(block);
}

/// Declares that every block built has all its predecessors.
pub fn seal_all(builder: &mut FunctionBuilder<'_>) {
    builder.seal_all_blocks();
}

/// Enters `builder`'s function at a new first block holding its parameters, which it returns.
pub fn function_entry(builder: &mut FunctionBuilder<'_>) -> Vec<ir::Value> {
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.block_params(entry).to_vec()
}

/// A stack slot of `bytes` bytes, aligned to `1 << align_shift`.
pub fn explicit_slot(builder: &mut FunctionBuilder<'_>, bytes: u32, align_shift: u8) -> ir::StackSlot {
    builder.create_sized_stack_slot(ir::StackSlotData::new(
        ir::StackSlotKind::ExplicitSlot,
        bytes,
        align_shift,
    ))
}

/// A new variable of machine type `ty`.
pub fn declare_variable(builder: &mut FunctionBuilder<'_>, ty: ir::Type) -> cranelift_frontend::Variable {
    builder.declare_var(ty)
}

/// Makes `value` the value of `variable` from here on.
pub fn define_variable(builder: &mut FunctionBuilder<'_>, variable: cranelift_frontend::Variable, value: ir::Value) {
    builder.def_var(variable, value);
}

/// The value of `variable` at this point of the function.
pub fn read_variable(builder: &mut FunctionBuilder<'_>, variable: cranelift_frontend::Variable) -> ir::Value {
    builder.use_var(variable)
}

/// The function reference of the imported user function `(namespace, index)`, of signature `abi`, colocated.
pub fn import_user_function(
    builder: &mut FunctionBuilder<'_>,
    abi: ir::Signature,
    namespace: u32,
    index: u32,
) -> ir::FuncRef {
    let signature = builder.import_signature(abi);
    let name = builder
        .func
        .declare_imported_user_function(ir::UserExternalName::new(namespace, index));
    builder.import_function(ir::ExtFuncData {
        name: ir::ExternalName::user(name),
        signature,
        colocated: true,
        patchable: false,
    })
}
