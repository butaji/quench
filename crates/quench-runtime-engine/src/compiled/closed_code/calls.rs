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

/// Bytes of one word of a call's argument record (`passed`): a trampoline loads word `n` from `n` times this.
const RECORD_WORD_BYTES: u32 = 8;
/// The alignment of an argument record, as a power of two: its words'.
const RECORD_ALIGN_SHIFT: u8 = 3;

/// The call instruction of `callee` with `arguments`.
pub(super) fn call_site(
    builder: &mut FunctionBuilder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
) -> cranelift_codegen::ir::Inst {
    let passed = passed(builder, callee, arguments);
    builder.ins().call(callee, &passed)
}

/// What a call of `callee` passes for `arguments`: themselves, or, where `callee` keeps every register (`preserve_all`,
/// a rare path's row through its trampoline), the address of a frame record of them, its one parameter. Such a call
/// clobbers nothing and fixes one register, so a value live across it keeps its register on the paths that skip it.
fn passed(
    builder: &mut FunctionBuilder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
) -> Vec<ir::Value> {
    let signature = &builder.func.dfg.signatures[builder.func.dfg.ext_funcs[callee].signature];
    if signature.call_conv != ir::CallConv::PreserveAll {
        return arguments.to_vec();
    }
    let pointer = signature.params[0].value_type;
    let slot = builder.create_sized_stack_slot(ir::StackSlotData::new(
        ir::StackSlotKind::ExplicitSlot,
        RECORD_WORD_BYTES * arguments.len() as u32,
        RECORD_ALIGN_SHIFT,
    ));
    for (word, argument) in arguments.iter().enumerate() {
        let offset = (RECORD_WORD_BYTES * word as u32) as i32;
        builder.ins().stack_store(pointer, *argument, slot, offset);
    }
    vec![slot_address(builder, pointer, slot)]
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
