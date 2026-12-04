//! Quench: a call whose results the function returns as they are becomes a tail call.
//!
//! Where a block ends in `call f(args)` and then returns exactly the call's results, in order (directly, or by a
//! jump to a block that only returns its parameters), the caller has nothing left to do after `f`: the call becomes
//! `return_call f(args)`, which leaves the caller's frame before jumping to `f`, and `f` returns straight to the
//! caller's caller. A function whose only calls are such tail calls keeps no frame at all where it holds nothing
//! on the stack, as a leaf does.
//!
//! Only where the caller's convention allows tail calls, the callee's is the same, and the caller has no stack
//! slots: an argument could point into a slot, which the tail call would free.
use crate::ir::{Block, BlockArg, Function, Inst, InstructionData, Opcode, Value};
use alloc::vec::Vec;

/// Turns every call the function returns as it is into a tail call; returns whether any changed.
pub(crate) fn run(func: &mut Function) -> bool {
    if !func.signature.call_conv.supports_tail_calls()
        || !func.sized_stack_slots.is_empty()
        || !func.dynamic_stack_slots.is_empty()
    {
        return false;
    }
    let blocks: Vec<Block> = func.layout.blocks().collect();
    let mut changed = false;
    for block in blocks {
        let Some(last) = func.layout.last_inst(block) else { continue };
        let Some(call) = func.layout.prev_inst(last) else { continue };
        if !returns_results(func, call, last) || !same_convention(func, call) {
            continue;
        }
        let data = match func.dfg.insts[call] {
            InstructionData::Call { args, func_ref, .. } => {
                InstructionData::Call { opcode: Opcode::ReturnCall, args, func_ref }
            }
            InstructionData::CallIndirect { args, sig_ref, .. } => {
                InstructionData::CallIndirect { opcode: Opcode::ReturnCallIndirect, args, sig_ref }
            }
            _ => continue,
        };
        func.layout.remove_inst(last);
        func.dfg.detach_inst_results(call);
        func.dfg.insts[call] = data;
        changed = true;
    }
    changed
}

/// Whether `last`, the instruction after the call `call`, returns the call's results as they are: a `return` of
/// them, or a jump passing them to a block whose one instruction returns its parameters in the same order.
fn returns_results(func: &Function, call: Inst, last: Inst) -> bool {
    if !matches!(func.dfg.insts[call].opcode(), Opcode::Call | Opcode::CallIndirect) {
        return false;
    }
    let results = func.dfg.inst_results(call);
    let resolved = |values: &[Value]| -> Vec<Value> { values.iter().map(|v| func.dfg.resolve_aliases(*v)).collect() };
    match func.dfg.insts[last] {
        InstructionData::MultiAry { opcode: Opcode::Return, args } => {
            resolved(args.as_slice(&func.dfg.value_lists)) == results
        }
        InstructionData::Jump { destination, .. } => {
            let target = destination.block(&func.dfg.value_lists);
            let mut insts = func.layout.block_insts(target);
            let (Some(only), None) = (insts.next(), insts.next()) else { return false };
            let InstructionData::MultiAry { opcode: Opcode::Return, args } = func.dfg.insts[only] else {
                return false;
            };
            let params = func.dfg.block_params(target);
            let passed: Vec<BlockArg> = destination.args(&func.dfg.value_lists).collect();
            let returned = resolved(args.as_slice(&func.dfg.value_lists));
            returned.len() == results.len()
                && returned.iter().zip(results).all(|(value, result)| {
                    let at = params.iter().position(|param| param == value);
                    match at.and_then(|at| passed.get(at).copied()) {
                        Some(BlockArg::Value(arg)) => func.dfg.resolve_aliases(arg) == *result,
                        _ => false,
                    }
                })
        }
        _ => false,
    }
}

/// Whether the callee of `call` has the caller's convention and returns what the caller returns.
fn same_convention(func: &Function, call: Inst) -> bool {
    let Some(sig_ref) = func.dfg.call_signature(call) else { return false };
    let signature = &func.dfg.signatures[sig_ref];
    signature.call_conv == func.signature.call_conv
        && signature.returns.len() == func.signature.returns.len()
        && signature.returns.iter().zip(&func.signature.returns).all(|(a, b)| a.value_type == b.value_type)
}
