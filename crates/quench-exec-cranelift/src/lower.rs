//! Lowers one toy block to Cranelift IR on the shared frame, then compiles and finalizes it.
//! The function has the [`Code`] signature: `(frame, run, at) -> (frame, next)`, which the
//! SystemV convention returns in rax:rdx, the same two words as `Exit`.
//!
//! Every block exits to the trampoline with the next point, so the trampoline counts the run
//! and weighs the block. A direct tail call to the target's cell is not possible through
//! `Code`: `return_call_indirect` needs the `tail` calling convention, whose arguments are not
//! in the SystemV registers `Code` receives them in.

use std::mem::size_of;

use cranelift_codegen::Context;
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::I64;
use cranelift_codegen::ir::{AbiParam, InstBuilder, MemFlagsData, Signature, Value};
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::JITModule;
use cranelift_module::{Linkage, Module};
use quench_exec::frame::HEADER_WORDS;
use quench_exec::{BlockId, Code, Next, Word};

use crate::toy::{Add, End, ToyBlock};

/// Bytes in one frame word.
const WORD_BYTES: i32 = size_of::<Word>() as i32;
/// Parameters of a [`Code`]: the frame, the run context and the entry point.
const PARAMS: usize = 3;
/// Results of a [`Code`]: the frame and the next point.
const RESULTS: usize = 2;

/// Byte offset of register `reg` from the frame pointer.
fn reg_offset(reg: u8) -> i32 {
    (HEADER_WORDS as i32 + i32::from(reg)) * WORD_BYTES
}

/// Frame accesses are aligned and in bounds, so they are trusted.
fn load_reg(fb: &mut FunctionBuilder, frame: Value, reg: u8) -> Value {
    fb.ins()
        .load(I64, MemFlagsData::trusted(), frame, reg_offset(reg))
}

fn store_reg(fb: &mut FunctionBuilder, frame: Value, reg: u8, value: Value) {
    fb.ins()
        .store(MemFlagsData::trusted(), value, frame, reg_offset(reg));
}

/// The bits of a [`Next`] as an IR constant.
fn next_const(fb: &mut FunctionBuilder, next: Next) -> Value {
    // SAFETY: `Next` is a transparent `u64`.
    let bits = unsafe { std::mem::transmute::<Next, Word>(next) };
    fb.ins().iconst(I64, bits as i64)
}

fn lower_adds(fb: &mut FunctionBuilder, frame: Value, adds: &[Add]) {
    for add in adds {
        let a = load_reg(fb, frame, add.a);
        let b = load_reg(fb, frame, add.b);
        let sum = fb.ins().iadd(a, b);
        store_reg(fb, frame, add.dst, sum);
    }
}

/// Returns to the trampoline at `target`, which counts the run and weighs the block.
fn exit_to(fb: &mut FunctionBuilder, frame: Value, target: BlockId) {
    let at = next_const(fb, Next::enter(target));
    fb.ins().return_(&[frame, at]);
}

/// The block's exit: a jump, a branch on `r[a] < r[b]`, or the end of the run.
fn lower_end(fb: &mut FunctionBuilder, frame: Value, end: End) {
    match end {
        End::Goto(target) => exit_to(fb, frame, target),
        End::Halt => {
            let halt = next_const(fb, Next::HOST);
            fb.ins().return_(&[frame, halt]);
        }
        End::Less {
            a,
            b,
            then,
            otherwise,
        } => {
            let x = load_reg(fb, frame, a);
            let y = load_reg(fb, frame, b);
            let less = fb.ins().icmp(IntCC::UnsignedLessThan, x, y);
            let then_block = fb.create_block();
            let else_block = fb.create_block();
            fb.ins().brif(less, then_block, &[], else_block, &[]);
            fb.switch_to_block(then_block);
            fb.seal_block(then_block);
            exit_to(fb, frame, then);
            fb.switch_to_block(else_block);
            fb.seal_block(else_block);
            exit_to(fb, frame, otherwise);
        }
    }
}

fn lower_function(
    ctx: &mut Context,
    fctx: &mut FunctionBuilderContext,
    config: TargetFrontendConfig,
    sig: &Signature,
    block: &ToyBlock,
) {
    ctx.func.signature = sig.clone();
    let mut fb = FunctionBuilder::new(&mut ctx.func, fctx);
    let entry = fb.create_block();
    fb.append_block_params_for_function_params(entry);
    fb.switch_to_block(entry);
    fb.seal_block(entry);
    let frame = fb.block_params(entry)[0];
    lower_adds(&mut fb, frame, block.adds);
    lower_end(&mut fb, frame, block.end);
    fb.finalize(config);
}

fn code_signature(module: &JITModule) -> Signature {
    let mut sig = module.make_signature();
    sig.params.extend((0..PARAMS).map(|_| AbiParam::new(I64)));
    sig.returns.extend((0..RESULTS).map(|_| AbiParam::new(I64)));
    sig
}

/// Compiles `block` into `module` under `name`. Returns its code and the bytes it occupies, or
/// `None` when Cranelift refuses it (the depth then refuses the block).
///
/// The code stays valid while `module` lives: the caller keeps the module alongside the code.
pub fn compile(module: &mut JITModule, name: &str, block: &ToyBlock) -> Option<(Code, u64)> {
    let sig = code_signature(module);
    let mut ctx = module.make_context();
    let mut fctx = FunctionBuilderContext::new();
    lower_function(&mut ctx, &mut fctx, module.target_config(), &sig, block);
    let id = module.declare_function(name, Linkage::Local, &sig).ok()?;
    module.define_function(id, &mut ctx).ok()?;
    let bytes = ctx
        .compiled_code()
        .map_or(0, |code| code.code_buffer().len() as u64);
    module.clear_context(&mut ctx);
    module.finalize_definitions().ok()?;
    let ptr = module.get_finalized_function(id);
    // SAFETY: `ptr` is the finalized code of a function with the `Code` signature, and it lives
    // as long as the module, which the caller keeps alongside the returned code.
    let code = unsafe { std::mem::transmute::<*const u8, Code>(ptr) };
    Some((code, bytes))
}
