//! The entry a closure-world call goes through: it passes the argument words to the native body
//! and stores the result word. A fault in the body makes the entry return 0, and the printed
//! closure body runs instead (native code is pure except for allocation, so the rerun is exact).

use cranelift_codegen::ir::{AbiParam, Function, FuncRef, InstBuilder, MemFlagsData, Signature, Value, types};
use cranelift_codegen::isa::{CallConv, TargetFrontendConfig};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};

use super::helpers::Ctx;

/// Bytes per word.
const WORD_BYTES: usize = std::mem::size_of::<u64>();
/// The entry's arguments: the context, the argument words, the result slot.
const ENTRY_ARGS: usize = 3;

/// The signature of every entry: `(ctx, words: *const u64, out: *mut u64) -> ok`.
pub fn signature() -> Signature {
    let mut sig = Signature::new(CallConv::SystemV);
    sig.params.extend((0..ENTRY_ARGS).map(|_| AbiParam::new(types::I64)));
    sig.returns.push(AbiParam::new(types::I32));
    sig
}

/// The native body's signature: `(ctx, arity words) -> result word`.
pub fn body_signature(arity: usize) -> Signature {
    let mut sig = Signature::new(CallConv::SystemV);
    sig.params.extend((0..=arity).map(|_| AbiParam::new(types::I64)));
    sig.returns.push(AbiParam::new(types::I64));
    sig
}

/// Defines the entry that calls `callee`, a native body of `arity` parameters, in `func`.
pub fn define(func: &mut Function, ctx: &mut FunctionBuilderContext, config: TargetFrontendConfig, callee: FuncRef, arity: usize) {
    let mut fb = FunctionBuilder::new(func, ctx);
    let entry = fb.create_block();
    fb.append_block_params_for_function_params(entry);
    fb.switch_to_block(entry);
    let params = fb.block_params(entry).to_vec();
    let (ctx_ptr, words, out) = (params[0], params[1], params[2]);
    let mut args = vec![ctx_ptr];
    args.extend((0..arity).map(|i| fb.ins().load(types::I64, MemFlagsData::trusted(), words, (i * WORD_BYTES) as i32)));
    let inst = fb.ins().call(callee, &args);
    let result = fb.inst_results(inst)[0];
    store_result(&mut fb, ctx_ptr, result, out);
    fb.seal_all_blocks();
    fb.finalize(config);
}

/// Stores `result` at `out` and returns 1, unless the body faulted (then 0).
fn store_result(fb: &mut FunctionBuilder, ctx: Value, result: Value, out: Value) {
    let fault = fb.ins().load(types::I64, MemFlagsData::trusted(), ctx, FAULT_OFFSET);
    let ok_block = fb.create_block();
    let fail = fb.create_block();
    fb.ins().brif(fault, fail, &[], ok_block, &[]);
    fb.switch_to_block(ok_block);
    fb.ins().store(MemFlagsData::trusted(), result, out, 0);
    let one = fb.ins().iconst(types::I32, 1);
    fb.ins().return_(&[one]);
    fb.switch_to_block(fail);
    let zero = fb.ins().iconst(types::I32, 0);
    fb.ins().return_(&[zero]);
}

/// The byte offset of the fault flag in `Ctx`.
const FAULT_OFFSET: i32 = std::mem::offset_of!(Ctx, fault) as i32;
