//! Lowers one toy block to Cranelift IR on the shared frame, then compiles and finalizes it.
//!
//! A block compiles to two functions:
//! - the tail body, in the `tail` calling convention: `(frame, run, next) -> (frame, next)`.
//!   Each transfer to a block `K` reads `K`'s cell. A cell without a tail entry, or a run that
//!   is due to be weighed, leaves to the trampoline at `Next::enter(K)`, which counts the run
//!   and weighs. Otherwise the transfer counts the run itself and tail-calls `K`'s tail body, so
//!   a chain of native blocks runs in constant stack.
//! - the SystemV wrapper with the [`Code`] signature, which calls the body and returns its
//!   results: what the trampoline and the base depth call.

use std::mem::size_of;

use cranelift_codegen::Context;
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::I64;
use cranelift_codegen::ir::{
    AbiParam, FuncRef, InstBuilder, MemFlagsData, SigRef, Signature, Value,
};
use cranelift_codegen::isa::{CallConv, TargetFrontendConfig};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::JITModule;
use cranelift_module::{FuncId, Linkage, Module};
use quench_core::kernel::frame::HEADER_WORDS;
use quench_core::kernel::cells::{CELL_SIZE, RUNS_OFFSET, TAIL_OFFSET, WEIGH_AT_OFFSET};
use quench_core::kernel::run::CELLS_OFFSET;
use quench_core::kernel::{BlockId, Code, Next, Word};

use crate::toy::{Add, End, ToyBlock};

/// Bytes in one frame word.
const WORD_BYTES: i32 = size_of::<Word>() as i32;
/// Parameters of a [`Code`] and of a tail body: the frame, the run context and the entry point.
const PARAMS: usize = 3;
/// Results of a [`Code`] and of a tail body: the frame and the next point.
const RESULTS: usize = 2;

/// A block compiled to its two entries, and the bytes they occupy.
pub struct Compiled {
    /// The SystemV entry: the wrapper that calls the body.
    pub code: Code,
    /// The tail-cc entry that native code tail-calls.
    pub tail: *const u8,
    pub bytes: u64,
}

/// The values a tail body's blocks share: its frame and run context, and the signature a tail
/// call to another block's tail body uses.
#[derive(Clone, Copy)]
struct Body {
    frame: Value,
    run: Value,
    tail_sig: SigRef,
}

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

/// Byte offset, from the table base, of `field` in `block`'s cell.
fn cell_field(block: BlockId, field: usize) -> i32 {
    (block.0 as usize * CELL_SIZE + field) as i32
}

fn load_word(fb: &mut FunctionBuilder, base: Value, offset: i32) -> Value {
    fb.ins().load(I64, MemFlagsData::trusted(), base, offset)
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

/// Transfers control to `target`. A target with a tail entry and no weighing due is entered
/// natively: its run is counted here (the trampoline would count it), then its tail body runs.
/// Every other case returns `Next::enter(target)` to the trampoline, which counts it.
fn transfer(fb: &mut FunctionBuilder, body: Body, target: BlockId) {
    let cells = load_word(fb, body.run, CELLS_OFFSET as i32);
    let tail = load_word(fb, cells, cell_field(target, TAIL_OFFSET));
    let enter = next_const(fb, Next::enter(target));
    let count = fb.create_block();
    let leave = fb.create_block();
    let has_tail = fb.ins().icmp_imm_u(IntCC::NotEqual, tail, 0);
    fb.ins().brif(has_tail, count, &[], leave, &[]);

    fb.switch_to_block(count);
    fb.seal_block(count);
    let runs_now = load_word(fb, cells, cell_field(target, RUNS_OFFSET));
    let runs = fb.ins().iadd_imm_u(runs_now, 1);
    let weigh_at = load_word(fb, cells, cell_field(target, WEIGH_AT_OFFSET));
    let due = fb.ins().icmp(IntCC::Equal, runs, weigh_at);
    let jump = fb.create_block();
    fb.ins().brif(due, leave, &[], jump, &[]);

    fb.switch_to_block(jump);
    fb.seal_block(jump);
    fb.ins().store(
        MemFlagsData::trusted(),
        runs,
        cells,
        cell_field(target, RUNS_OFFSET),
    );
    fb.ins()
        .return_call_indirect(body.tail_sig, tail, &[body.frame, body.run, enter]);

    fb.switch_to_block(leave);
    fb.seal_block(leave);
    fb.ins().return_(&[body.frame, enter]);
}

/// The block's exit: a jump, a branch on `r[a] < r[b]`, or the end of the run.
fn lower_end(fb: &mut FunctionBuilder, body: Body, end: End) {
    match end {
        End::Goto(target) => transfer(fb, body, target),
        End::Halt => {
            let halt = next_const(fb, Next::HOST);
            fb.ins().return_(&[body.frame, halt]);
        }
        End::Less {
            a,
            b,
            then,
            otherwise,
        } => {
            let x = load_reg(fb, body.frame, a);
            let y = load_reg(fb, body.frame, b);
            let less = fb.ins().icmp(IntCC::UnsignedLessThan, x, y);
            let then_block = fb.create_block();
            let else_block = fb.create_block();
            fb.ins().brif(less, then_block, &[], else_block, &[]);
            fb.switch_to_block(then_block);
            fb.seal_block(then_block);
            transfer(fb, body, then);
            fb.switch_to_block(else_block);
            fb.seal_block(else_block);
            transfer(fb, body, otherwise);
        }
    }
}

fn lower_body(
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
    let params = fb.block_params(entry);
    let body = Body {
        frame: params[0],
        run: params[1],
        tail_sig: fb.import_signature(sig.clone()),
    };
    lower_adds(&mut fb, body.frame, block.adds);
    lower_end(&mut fb, body, block.end);
    fb.finalize(config);
}

/// The SystemV entry: forwards its arguments to the tail body and returns what it returns.
fn lower_wrapper(
    ctx: &mut Context,
    fctx: &mut FunctionBuilderContext,
    config: TargetFrontendConfig,
    sig: &Signature,
    body: FuncRef,
) {
    ctx.func.signature = sig.clone();
    let mut fb = FunctionBuilder::new(&mut ctx.func, fctx);
    let entry = fb.create_block();
    fb.append_block_params_for_function_params(entry);
    fb.switch_to_block(entry);
    fb.seal_block(entry);
    let args = fb.block_params(entry).to_vec();
    let call = fb.ins().call(body, &args);
    let results = fb.inst_results(call).to_vec();
    fb.ins().return_(&results);
    fb.finalize(config);
}

fn code_signature(module: &JITModule) -> Signature {
    let mut sig = module.make_signature();
    sig.params.extend((0..PARAMS).map(|_| AbiParam::new(I64)));
    sig.returns.extend((0..RESULTS).map(|_| AbiParam::new(I64)));
    sig
}

fn tail_signature(module: &JITModule) -> Signature {
    let mut sig = code_signature(module);
    sig.call_conv = CallConv::Tail;
    sig
}

/// Defines `id` from `ctx`, clears the context, and returns the bytes the function occupies.
fn define(module: &mut JITModule, ctx: &mut Context, id: FuncId) -> Option<u64> {
    module.define_function(id, ctx).ok()?;
    let bytes = ctx
        .compiled_code()
        .map_or(0, |code| code.code_buffer().len() as u64);
    module.clear_context(ctx);
    Some(bytes)
}

/// Compiles `block` into `module` under `name` (and its tail body under `name` with a `_tail`
/// suffix). Returns both entries, or `None` when Cranelift refuses the block (the depth then
/// refuses it).
///
/// The code stays valid while `module` lives: the caller keeps the module alongside the code.
pub fn compile(module: &mut JITModule, name: &str, block: &ToyBlock) -> Option<Compiled> {
    let system = code_signature(module);
    let tail = tail_signature(module);
    let body_id = module
        .declare_function(&format!("{name}_tail"), Linkage::Local, &tail)
        .ok()?;
    let mut ctx = module.make_context();
    let mut fctx = FunctionBuilderContext::new();
    lower_body(&mut ctx, &mut fctx, module.target_config(), &tail, block);
    let body_bytes = define(module, &mut ctx, body_id)?;

    let wrapper_id = module
        .declare_function(name, Linkage::Local, &system)
        .ok()?;
    let body_ref = module.declare_func_in_func(body_id, &mut ctx.func);
    let mut fctx = FunctionBuilderContext::new();
    lower_wrapper(
        &mut ctx,
        &mut fctx,
        module.target_config(),
        &system,
        body_ref,
    );
    let wrapper_bytes = define(module, &mut ctx, wrapper_id)?;

    module.finalize_definitions().ok()?;
    let code_ptr = module.get_finalized_function(wrapper_id);
    let tail_ptr = module.get_finalized_function(body_id);
    // SAFETY: `code_ptr` is the finalized code of a function with the `Code` signature, and it
    // lives as long as the module, which the caller keeps alongside the returned code.
    let code = unsafe { std::mem::transmute::<*const u8, Code>(code_ptr) };
    Some(Compiled {
        code,
        tail: tail_ptr,
        bytes: body_bytes + wrapper_bytes,
    })
}
