//! Multi-block inlining of small forward-branch leaves.

use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::Module;
use quench_runtime::bytecode::{Op, WideInstruction};
use quench_runtime::staged::Invocation;
use super::Body;
const MAX: usize = 25;
impl Body<'_> {
    pub(super) fn inline_cfg<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, target: u32, invocation: Invocation, registers: &[Variable], this: Value) -> Result<Option<Value>, String> {
        let Some((code, regs, params, locals)) = self.inlinable_cfg(target) else { return Ok(None) };
        let variables: Vec<Variable> = (0..usize::from(regs + locals)).map(|_| builder.declare_var(types::I32)).collect();
        let receiver = self.receiver(builder, invocation, registers, this);
        for index in 0..params {
            let argument = self.argument(builder, invocation, index, registers);
            if let Some(slot) = variables.get(usize::from(index)).copied() { builder.def_var(slot, argument); }
        }
        let body = super::Body { id: target, plan: self.plan, declared: self.declared, program: self.program,
            global_vars: std::cell::RefCell::new(Vec::new()), constants: std::cell::RefCell::new(Vec::new()),
            const_regs: std::cell::RefCell::new(vec![None; usize::from(regs)]), arena_base: std::cell::RefCell::new(*self.arena_base.borrow()) };
        let blocks = blocks(builder, &code);
        let join = builder.create_block(); builder.append_block_param(join, types::I32);
        let out = builder.create_block();
        builder.ins().jump(blocks[0].ok_or("no entry")?, &[]);
        let term = emit_cfg(module, builder, &body, &code, &blocks, &variables, receiver, join, out)?;
        if !term { builder.ins().jump(out, &[]); }
        builder.switch_to_block(out); builder.seal_block(out);
        let zero = builder.ins().iconst(types::I32, i64::from(super::super::plan::NULL));
        builder.ins().jump(join, &[zero.into()]);
        builder.switch_to_block(join); builder.seal_block(join);
        Ok(Some(builder.block_params(join)[0]))
    }
    fn inlinable_cfg(&self, target: u32) -> Option<(Vec<WideInstruction>, u16, u16, u16)> {
        let function = self.program.function(target as usize);
        let code: Vec<WideInstruction> = function.instructions().collect();
        if code.len() > MAX { return None; }
        let forward = code.iter().enumerate().all(|(pc, ins)| !matches!(ins.op(), Op::Jump | Op::JumpFalse | Op::JumpTrue | Op::JumpBinaryFalse) || ins.jump_target() > pc as u32);
        let ok = code.iter().all(|ins| matches!(ins.op(), Op::LoadConst | Op::Move | Op::LoadThis | Op::GetField | Op::SetField | Op::SetThisField | Op::Binary | Op::NumericAdd | Op::IncDec | Op::Unary | Op::ToNumeric | Op::LoadCapture | Op::LoadLocalPlain | Op::StoreLocalPlain | Op::GetIndex | Op::SetIndex | Op::Nop | Op::Jump | Op::JumpFalse | Op::JumpTrue | Op::JumpBinaryFalse | Op::Return));
        (forward && ok).then_some((code, function.registers, function.params, function.locals))
    }
}
fn emit_cfg<M: Module>(module: &mut M, builder: &mut FunctionBuilder, body: &Body<'_>, code: &[WideInstruction], blocks: &[Option<cranelift_codegen::ir::Block>], variables: &[Variable], receiver: Value, join: cranelift_codegen::ir::Block, out: cranelift_codegen::ir::Block) -> Result<bool, String> {
    let (mut term, mut cur) = (false, false);
    for (pc, ins) in code.iter().copied().enumerate() {
        let pc = pc as u32;
        if let Some(block) = blocks.get(pc as usize).copied().flatten() {
            if cur && !term { builder.ins().jump(block, &[]); }
            builder.switch_to_block(block); cur = true;
        } else if term { continue; }
        if ins.op() == Op::Return {
            let value = builder.use_var(variables[usize::from(ins.a())]);
            builder.ins().jump(join, &[value.into()]); term = true;
        } else if matches!(ins.op(), Op::Jump | Op::JumpFalse | Op::JumpTrue | Op::JumpBinaryFalse) {
            body.flow(module, builder, pc, ins, variables, None, blocks, out)?; term = true;
        } else {
            body.value(module, builder, pc, ins, variables, receiver)?;
            if ins.returns_from_frame() {
                let value = builder.use_var(variables[usize::from(ins.result_register())]);
                builder.ins().jump(join, &[value.into()]); term = true;
            } else if let Some(next) = blocks.get(pc as usize + 1).copied().flatten() { builder.ins().jump(next, &[]); term = true; } else { term = false; }
        }
    }
    Ok(term)
}

fn blocks(builder: &mut FunctionBuilder, code: &[WideInstruction]) -> Vec<Option<cranelift_codegen::ir::Block>> {
    let mut blocks = vec![None; code.len().max(1)];
    for pc in leaders(code) { if let Some(slot) = blocks.get_mut(pc as usize) { *slot = Some(builder.create_block()); } }
    blocks
}
fn leaders(code: &[WideInstruction]) -> Vec<u32> {
    let mut v = vec![0u32];
    for (pc, ins) in code.iter().enumerate() { let pc = pc as u32; match ins.op() { Op::Jump => v.push(ins.jump_target()), Op::JumpFalse | Op::JumpTrue | Op::JumpBinaryFalse => { v.push(ins.jump_target()); v.push(pc + 1); } _ => {} } }
    v.sort_unstable(); v.dedup(); v
}

fn jump_target_of(ins: WideInstruction) -> u32 {
    if matches!(ins.op(), Op::Jump | Op::JumpFalse | Op::JumpTrue | Op::JumpBinaryFalse) { ins.jump_target() } else { 0 }
}
