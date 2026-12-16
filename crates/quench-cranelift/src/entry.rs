//! Entry of one Block on the shared frame: two functions that run the Block's code in place and
//! exit to its successor. The tail body is the Block's native entry in the `tail` calling
//! convention; it tail-calls the next native Block with no frame growth. The SystemV wrapper is
//! the [`quench_exec::Code`] that the executor and the base depth call. Both are lowered through
//! the same algebra as every Block.

use std::convert::Infallible;
use std::mem::size_of;

use cranelift_codegen::ir::{self, AbiParam, Value};
use cranelift_codegen::isa::{CallConv, TargetIsa};
use quench_exec::frame::HEADER_WORDS;
use quench_exec::memo::{CELL_SIZE, RUNS_OFFSET, TAIL_OFFSET, WEIGH_AT_OFFSET};
use quench_exec::run::CELLS_OFFSET;
use quench_exec::{BlockId, Next, Word};
use quench_machine::{Binary, Compare, Machine, Place, Signature, Slot, Target};

use crate::compile::lower_with;
use crate::slots::ir_signature;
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

/// Function ids of the two functions that an entry lowers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryIds {
    /// The SystemV wrapper with the [`quench_exec::Code`] signature.
    pub code: u32,
    /// The tail body: the Block's native entry, in the `tail` calling convention.
    pub tail: u32,
}

/// Lower Block `block` (with `signature`) as the two functions `ids`. The tail body loads the
/// block's parameters from the frame registers, calls the block, stores its results into the
/// registers from 0, and transfers to `successor`. The wrapper calls the tail body and returns
/// its two results. Returns the blocks the tail body calls directly.
pub fn entry<S: Sink>(
    sink: &mut S,
    isa: &dyn TargetIsa,
    ids: EntryIds,
    block: u32,
    signature: &Signature,
    edges: Edges,
    successor: Successor,
) -> Vec<u32> {
    let tail_sig = tail_signature(isa);
    let body =
        lower_with::<S, Infallible>(sink, isa, ids.tail, tail_sig.clone(), edges, |m, params| {
            emit_body(m, params, isa, block, signature, successor);
            Ok(())
        });
    let Ok(callees) = body;
    let wrapper = lower_with::<S, Infallible>(
        sink,
        isa,
        ids.code,
        code_signature(isa),
        edges,
        |m, params| {
            emit_wrapper(m, params, ids.tail, tail_sig);
            Ok(())
        },
    );
    let Ok(_) = wrapper;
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

/// Cranelift signature of a tail body: the Code signature in the `tail` convention.
fn tail_signature(isa: &dyn TargetIsa) -> ir::Signature {
    let mut sig = code_signature(isa);
    sig.call_conv = CallConv::Tail;
    sig
}

/// Byte offset from the frame pointer of register `index`.
const fn register_offset(index: usize) -> i32 {
    ((HEADER_WORDS + index) * size_of::<Word>()) as i32
}

/// A byte offset of the entry table or the run context as the `i32` the algebra takes. Every
/// offset named here is a field of a `repr(C)` record of a few words, so it fits.
const fn offset_i32(offset: usize) -> i32 {
    offset as i32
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

/// Body of the tail function: loads the parameters, calls the block, stores the results, then
/// transfers. All loads come before the call, so no parameter read follows a store.
fn emit_body<S: Sink>(
    m: &mut Clif<'_, S>,
    params: &[Value],
    isa: &dyn TargetIsa,
    block: u32,
    signature: &Signature,
    successor: Successor,
) {
    let [frame, run, _at] = *params else {
        unreachable!("a Code has exactly {PARAMS} parameters")
    };
    let loaded: Vec<Value> = signature
        .params
        .iter()
        .enumerate()
        .map(|(i, &slot)| m.load(Place::Frame, slot, frame, register_offset(i)))
        .collect();
    // The block is lowered in the default convention, not this body's `tail` convention, so it
    // is called with that signature and recorded as a callee here.
    let block_sig = ir_signature(signature, isa.default_call_conv(), isa.pointer_type());
    m.callees.push(block);
    let results = m.call_direct_with(block, block_sig, &loaded);
    for (j, (&slot, &value)) in signature.results.iter().zip(&results).enumerate() {
        m.store(Place::Frame, slot, frame, register_offset(j), value);
    }
    transfer(m, frame, run, successor);
}

/// Body of the SystemV wrapper: calls the tail body with its own parameters and returns its results.
fn emit_wrapper<S: Sink>(
    m: &mut Clif<'_, S>,
    params: &[Value],
    tail: u32,
    tail_sig: ir::Signature,
) {
    let results = m.call_direct_with(tail, tail_sig, params);
    m.ret(&results);
}

/// The Block's exit, the last step of the tail body: the host returns to the host, a Block
/// transfers through its cell.
fn transfer<S: Sink>(m: &mut Clif<'_, S>, frame: Value, run: Value, successor: Successor) {
    match successor {
        Successor::Host => {
            let host = m.constant(Slot::I64, successor_bits(Successor::Host));
            m.ret(&[frame, host]);
        }
        Successor::Block(target) => transfer_block(m, frame, run, target),
    }
}

/// Transfer to `target` through its entry cell. A cell with a tail body and no weighing due is
/// entered natively: its run is counted here, as the trampoline would count it, and its tail body
/// is tail-called with the same frame, run and next. Any other case returns `Next::enter(target)`
/// to the trampoline, which counts and weighs it.
fn transfer_block<S: Sink>(m: &mut Clif<'_, S>, frame: Value, run: Value, target: BlockId) {
    let cells = m.load(Place::Static, Slot::Address, run, offset_i32(CELLS_OFFSET));
    let stride = m.constant(Slot::Address, (target.0 as usize * CELL_SIZE) as u64);
    let cell = m.binary(Binary::Add, Slot::Address, cells, stride);
    let tail = m.load(Place::Static, Slot::Address, cell, offset_i32(TAIL_OFFSET));
    let enter = m.constant(Slot::I64, successor_bits(Successor::Block(target)));
    let null = m.constant(Slot::Address, 0);
    let no_tail = m.compare(Compare::Equal, Slot::Address, tail, null);
    let leave = m.label(&[]);
    let count = m.label(&[]);
    m.branch(
        no_tail,
        Target {
            label: leave,
            args: &[],
        },
        Target {
            label: count,
            args: &[],
        },
    );

    m.enter(count);
    let (runs, due) = count_run(m, cell);
    let go = m.label(&[]);
    m.branch(
        due,
        Target {
            label: leave,
            args: &[],
        },
        Target {
            label: go,
            args: &[],
        },
    );

    m.enter(go);
    m.store(
        Place::Static,
        Slot::I64,
        cell,
        offset_i32(RUNS_OFFSET),
        runs,
    );
    m.tail(tail, &[frame, run, enter]);

    m.enter(leave);
    m.ret(&[frame, enter]);
}

/// Count one run of the cell at `cell`: the new run count, and whether it is the weighing run.
fn count_run<S: Sink>(m: &mut Clif<'_, S>, cell: Value) -> (Value, Value) {
    let runs_now = m.load(Place::Static, Slot::I64, cell, offset_i32(RUNS_OFFSET));
    let one = m.constant(Slot::I64, 1);
    let runs = m.binary(Binary::Add, Slot::I64, runs_now, one);
    let weigh_at = m.load(Place::Static, Slot::I64, cell, offset_i32(WEIGH_AT_OFFSET));
    let due = m.compare(Compare::Equal, Slot::I64, runs, weigh_at);
    (runs, due)
}
