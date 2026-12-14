//! The control a function's rows end in, realized as jumps, blocks and returns.
use super::super::homes;
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::{self, Flow};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Operand, Register, WideInstruction};

impl Definer<'_, '_, '_> {
    /// The control a row ends in, realized.
    pub(super) fn flow(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        flow: Flow,
        before: &quench_runtime::staged::abstract_frame::Snapshot,
    ) -> Result<bool, Missing> {
        let target = || instruction.jump_target() as usize;
        match flow {
            Flow::Jump => {
                let block = self.block(target())?;
                code::jump(self.builder, block, &[]);
            }
            Flow::Branch(condition) => {
                let (taken, on) = (self.block(target())?, self.block(pc + 1)?);
                closed::branch(self.builder, condition, taken, on);
            }
            Flow::Return(register) => self.ret(register, before)?,
            Flow::Raise(_) => return Err(Missing::Throw),
            Flow::Table(..) => return Err(Missing::BranchTable),
        }
        Ok(false)
    }

    pub(super) fn block(&self, pc: usize) -> Result<ir::Block, Missing> {
        self.blocks
            .get(pc)
            .copied()
            .flatten()
            .ok_or(Missing::NoBlock { pc })
    }

    /// Returns `register` as the signature returns it; the entry returns status 0.
    pub(super) fn ret(
        &mut self,
        register: Register,
        before: &quench_runtime::staged::abstract_frame::Snapshot,
    ) -> Result<(), Missing> {
        if self.index == self.module.entry {
            let status = code::constant(self.builder, types::I32, 0);
            code::ret(self.builder, &[status]);
            return Ok(());
        }
        let Some(rep) = self
            .signature
            .returned
            .filter(|rep| homes::machine(*rep).is_some())
        else {
            code::ret(self.builder, &[]);
            return Ok(());
        };
        let value = self.operand(Operand::register(register), rep, before)?;
        code::ret(self.builder, &[value]);
        Ok(())
    }
}
