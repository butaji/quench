//! The entry a closure-world call goes through: it checks that each NaN-boxed argument is an
//! integer word, unboxes it, runs the native body, and reboxes the result when it fits the
//! 48-bit payload. Any other case returns 0, and the printed closure body runs instead: the
//! native bodies are pure integer code, so the fallback recomputes the same call.

use cranelift_codegen::ir::{AbiParam, Block, Function, FuncRef, InstBuilder, MemFlagsData, Signature, Value, condcodes::IntCC, types};
use cranelift_codegen::isa::{CallConv, TargetFrontendConfig};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};

use crate::repr::word::{PAYLOAD_BITS, PAYLOAD_MASK, TAG_PREFIX, TAG_SHIFT};

/// The bits an integer word fixes: the tag prefix, and the tag's two high bits (zero for `TAG_INT`
/// and `TAG_I32`, which both decode as integers).
const INT_WORD_MASK: u64 = TAG_PREFIX | (0b110 << TAG_SHIFT);

/// The payload's sign extension: shifting a 48-bit payload to the top and back.
const EXTEND_SHIFT: i64 = (u64::BITS - PAYLOAD_BITS) as i64;
/// Bytes per boxed argument word.
const WORD_BYTES: usize = std::mem::size_of::<u64>();

/// The signature of every entry: `(words: *const u64, out: *mut u64) -> ok`.
pub fn signature() -> Signature {
    let mut sig = Signature::new(CallConv::SystemV);
    sig.params.push(AbiParam::new(types::I64));
    sig.params.push(AbiParam::new(types::I64));
    sig.returns.push(AbiParam::new(types::I32));
    sig
}

/// The native body's signature: `arity` `i64` parameters, an `i64` result.
pub fn body_signature(arity: usize) -> Signature {
    let mut sig = Signature::new(CallConv::SystemV);
    sig.params.extend((0..arity).map(|_| AbiParam::new(types::I64)));
    sig.returns.push(AbiParam::new(types::I64));
    sig
}

/// Defines the entry that calls `callee`, a native body of `arity` parameters, in `func`.
pub fn define(func: &mut Function, ctx: &mut FunctionBuilderContext, config: TargetFrontendConfig, callee: FuncRef, arity: usize) {
    let mut fb = FunctionBuilder::new(func, ctx);
    let entry = fb.create_block();
    fb.append_block_params_for_function_params(entry);
    fb.switch_to_block(entry);
    let (words, out) = (fb.block_params(entry)[0], fb.block_params(entry)[1]);
    let fail = fb.create_block();
    let args = load_args(&mut fb, words, arity, fail);
    let inst = fb.ins().call(callee, &args);
    let result = fb.inst_results(inst)[0];
    store_result(&mut fb, result, out, fail);
    fb.switch_to_block(fail);
    let no = fb.ins().iconst(types::I32, 0);
    fb.ins().return_(&[no]);
    fb.seal_all_blocks();
    fb.finalize(config);
}

/// The unboxed arguments, each checked to be an integer word; any other goes to `fail`.
fn load_args(fb: &mut FunctionBuilder, words: Value, arity: usize, fail: Block) -> Vec<Value> {
    let mut args = Vec::with_capacity(arity);
    for i in 0..arity {
        let word = fb.ins().load(types::I64, MemFlagsData::trusted(), words, (i * WORD_BYTES) as i32);
        let masked = fb.ins().band_imm_s(word, INT_WORD_MASK as i64);
        let is_int = fb.ins().icmp_imm_s(IntCC::Equal, masked, TAG_PREFIX as i64);
        let next = fb.create_block();
        fb.ins().brif(is_int, next, &[], fail, &[]);
        fb.switch_to_block(next);
        args.push(unbox(fb, word));
    }
    args
}

/// Stores the rebox of `result` at `out` and returns `1`, when `result` fits a word; else `fail`.
fn store_result(fb: &mut FunctionBuilder, result: Value, out: Value, fail: Block) {
    let round = unbox(fb, result);
    let in_range = fb.ins().icmp(IntCC::Equal, round, result);
    let fits = fb.create_block();
    fb.ins().brif(in_range, fits, &[], fail, &[]);
    fb.switch_to_block(fits);
    let boxed = rebox(fb, result);
    fb.ins().store(MemFlagsData::trusted(), boxed, out, 0);
    let ok = fb.ins().iconst(types::I32, 1);
    fb.ins().return_(&[ok]);
}

/// The 48-bit payload of an integer word, sign-extended.
fn unbox(fb: &mut FunctionBuilder, word: Value) -> Value {
    let up = fb.ins().ishl_imm_s(word, EXTEND_SHIFT);
    fb.ins().sshr_imm_s(up, EXTEND_SHIFT)
}

/// The word of an integer that fits the payload (the caller checked it).
fn rebox(fb: &mut FunctionBuilder, int: Value) -> Value {
    let payload = fb.ins().band_imm_s(int, PAYLOAD_MASK as i64);
    fb.ins().bor_imm_s(payload, TAG_PREFIX as i64)
}
