//! The calls a closed function makes: plain, protected by a handler, through a class set's dispatch table.
use super::*;
use cranelift_codegen::ir::InstBuilder;
use cranelift_frontend::FunctionBuilder;

/// Calls `callee` with `arguments`: its results.
pub fn call(
    builder: &mut FunctionBuilder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
) -> Vec<ir::Value> {
    let call = call_site(builder, callee, arguments);
    builder.inst_results(call).to_vec()
}

/// The call instruction of `callee` with `arguments`.
pub(super) fn call_site(
    builder: &mut FunctionBuilder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
) -> cranelift_codegen::ir::Inst {
    builder.ins().call(callee, arguments)
}

/// Calls `callee` where a handler protects the call (`try_call`): the call site names `landing` in the image's
/// site table, so a throw past it resumes there with the error in its one parameter (a `pointer`), and a return goes
/// on with the call's results. Leaves the builder in `landing`; the results are those of the block the caller
/// switches to after the handler's code, the second value returned.
pub fn protected_call(
    builder: &mut FunctionBuilder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
    pointer: ir::Type,
) -> (ir::Block, ir::Block) {
    use cranelift_codegen::ir::{BlockCall, ExceptionTableData, ExceptionTableItem};
    let signature = builder.func.dfg.ext_funcs[callee].signature;
    let returns: Vec<ir::Type> = builder.func.dfg.signatures[signature]
        .returns
        .iter()
        .map(|param| param.value_type)
        .collect();
    let normal = normal_block(builder, &returns);
    let landing = builder.create_block();
    builder.append_block_param(landing, pointer);
    let pool = &mut builder.func.dfg.value_lists;
    let returned = BlockCall::new(
        normal,
        (0..returns.len()).map(|at| ir::BlockArg::TryCallRet(at as u32)),
        pool,
    );
    let caught = BlockCall::new(landing, [ir::BlockArg::TryCallExn(0)], pool);
    let table = builder
        .func
        .dfg
        .exception_tables
        .push(ExceptionTableData::new(
            signature,
            returned,
            [ExceptionTableItem::Default(caught)],
        ));
    builder.ins().try_call(callee, arguments, table);
    builder.switch_to_block(landing);
    (landing, normal)
}

/// The block a call's normal return goes on in, with a parameter of each type in `returns`.
fn normal_block(builder: &mut FunctionBuilder<'_>, returns: &[ir::Type]) -> ir::Block {
    let normal = builder.create_block();
    for ty in returns {
        builder.append_block_param(normal, *ty);
    }
    normal
}

/// Calls the function a class set's dispatch table `table` (one address per class from `lowest` on) holds for the
/// class word `word` (the set is exact, so the word indexes an entry): one load and one indirect call, a safepoint
/// where `collects`.
pub fn table_call(
    builder: &mut FunctionBuilder<'_>,
    (table, lowest): (ir::Value, i64),
    word: ir::Value,
    (signature, collects): (cranelift_codegen::ir::SigRef, bool),
    arguments: &[ir::Value],
) -> Vec<ir::Value> {
    let pointer = builder.func.dfg.value_type(table);
    let bytes = i64::from(pointer.bytes());
    // The lowest class's bias is the load's displacement, so the address is one `table + word * 8 - bias` operand.
    let offset = builder.ins().imul_imm_s(word, bytes);
    let entry = builder.ins().iadd(table, offset);
    let flags = cranelift_codegen::ir::MemFlagsData::trusted()
        .with_readonly()
        .with_can_move();
    let bias = i32::try_from(lowest * bytes).unwrap_or(i32::MAX);
    let callee = builder.ins().load(pointer, flags, entry, -bias);
    let call = builder.ins().call_indirect(signature, callee, arguments);
    if !collects {
        builder.declare_call_cannot_collect(call);
    }
    builder.inst_results(call).to_vec()
}

/// The direct callee of each call instruction of `function`, in layout order (`None` for an indirect call).
fn calls(function: &ir::Function) -> Vec<(cranelift_codegen::ir::Inst, Option<ir::FuncRef>)> {
    let layout = &function.layout;
    layout
        .blocks()
        .flat_map(|block| layout.block_insts(block))
        .filter(|inst| function.dfg.insts[*inst].opcode().is_call())
        .map(|inst| match function.dfg.insts[inst] {
            cranelift_codegen::ir::InstructionData::Call { func_ref, .. } => (inst, Some(func_ref)),
            _ => (inst, None),
        })
        .collect()
}

/// Whether `function` calls nothing but the callees `only`: no other direct call and no indirect one.
pub fn calls_only(function: &ir::Function, only: &[ir::FuncRef]) -> bool {
    calls(function)
        .iter()
        .all(|(_, callee)| callee.is_some_and(|callee| only.contains(&callee)))
}

/// `function` without its calls of `callee`: a call with a result becomes the constant 0 of the result's type (its
/// readers then read 0), and one without goes.
pub fn erase_calls(function: &mut ir::Function, callee: ir::FuncRef) {
    for (inst, _) in calls(function).into_iter().filter(|(_, at)| *at == Some(callee)) {
        match function.dfg.inst_results(inst).first().copied() {
            Some(result) => {
                let ty = function.dfg.value_type(result);
                function.dfg.replace(inst).iconst(ty, 0);
            }
            None => function.layout.remove_inst(inst),
        }
    }
}
