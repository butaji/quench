//! Entry of one Block on the shared frame: the function that runs the Block's code in place and
//! exits to its successor. It is the Code of [`quench_exec::Code`], lowered through the same
//! machinery as every Block; the only difference is the signature and the body.

use std::convert::Infallible;
use std::mem::size_of;

use cranelift_codegen::ir::{self, AbiParam, Value};
use cranelift_codegen::isa::TargetIsa;
use quench_exec::frame::HEADER_WORDS;
use quench_exec::{BlockId, Next, Word};
use quench_machine::{Callee, Machine, Place, Signature, Slot};

use crate::compile::lower_with;
use crate::{Clif, Edges, Sink};

#[cfg(not(target_endian = "little"))]
compile_error!("frame registers are read at their low bytes, which needs a little-endian target");

/// Pointer-sized parameters of a [`quench_exec::Code`]: the frame, the run context and the entry.
const PARAMS: usize = 3;
/// Pointer-sized results of a [`quench_exec::Code`]: the frame and the next point.
const RESULTS: usize = 2;

/// Where the executor continues after a Block returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Successor {
    /// Continue at the entry of this block.
    Block(BlockId),
    /// Leave the executor: the run is over, or the host must act.
    Host,
}

/// Lower Block `block` (with `signature`) as function `id` with the Code ABI. The function
/// loads the block's parameters from the frame registers, calls the block, stores its results
/// into the registers from 0, and returns the frame with `successor`. Returns the callees.
pub fn entry<S: Sink>(
    sink: &mut S,
    isa: &dyn TargetIsa,
    id: u32,
    block: u32,
    signature: &Signature,
    edges: Edges,
    successor: Successor,
) -> Vec<u32> {
    let lowered =
        lower_with::<S, Infallible>(sink, isa, id, code_signature(isa), edges, |m, params| {
            emit_body(m, params, block, signature, successor);
            Ok(())
        });
    let Ok(callees) = lowered;
    callees
}

/// Cranelift signature of a Code on `isa`: pointer-sized parameters and results in the default
/// convention. Two pointer-sized results return in two registers (rax:rdx on SystemV, x0:x1 on
/// AAPCS64), the same two words as the `Exit` the executor reads.
fn code_signature(isa: &dyn TargetIsa) -> ir::Signature {
    let pointer = isa.pointer_type();
    let mut sig = ir::Signature::new(isa.default_call_conv());
    sig.params
        .extend((0..PARAMS).map(|_| AbiParam::new(pointer)));
    sig.returns
        .extend((0..RESULTS).map(|_| AbiParam::new(pointer)));
    sig
}

/// Byte offset from the frame pointer of register `index`.
const fn register_offset(index: usize) -> i32 {
    ((HEADER_WORDS + index) * size_of::<Word>()) as i32
}

/// The bits of the successor as the `next` word of the Exit.
fn successor_bits(successor: Successor) -> u64 {
    let next = match successor {
        Successor::Block(block) => Next::enter(block),
        Successor::Host => Next::HOST,
    };
    // SAFETY: `Next` is a transparent `u64`.
    unsafe { std::mem::transmute::<Next, Word>(next) }
}

/// Emit the body: all loads before the call, so no parameter read follows a store; then the
/// result stores, which make the results the next block's parameters in place; then the exit.
/// A parameter or result of a non-Tagged slot is read or written at its own width, which is its
/// low bytes in the register word.
fn emit_body<S: Sink>(
    m: &mut Clif<'_, S>,
    params: &[Value],
    block: u32,
    signature: &Signature,
    successor: Successor,
) {
    let [frame, _run, _at] = *params else {
        unreachable!("a Code has exactly {PARAMS} parameters")
    };
    let loaded: Vec<Value> = signature
        .params
        .iter()
        .enumerate()
        .map(|(i, &slot)| m.load(Place::Frame, slot, frame, register_offset(i)))
        .collect();
    let results = m.call(Callee::Direct(block), signature, &loaded);
    for (j, (&slot, &value)) in signature.results.iter().zip(&results).enumerate() {
        m.store(Place::Frame, slot, frame, register_offset(j), value);
    }
    let next = m.constant(Slot::I64, successor_bits(successor));
    m.ret(&[frame, next]);
}
