//! The control a function's rows end in, realized as jumps, blocks and returns.
use super::super::homes;
use super::Definer;
use quench_layers::engine::closed::{self, Flow};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Operand, Register, WideInstruction};

/// Only a standalone return reads the frame as it was before the instruction.
pub(super) enum ReturnSource<'a> {
    Before(&'a quench_runtime::staged::abstract_frame::AbstractFrame),
    Written,
}

impl Definer<'_, '_, '_> {
    /// The control a row ends in, realized.
    pub(super) fn flow(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        flow: Flow,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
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
            Flow::Return(register) => self.ret(register, ReturnSource::Before(before))?,
            Flow::Raise(_) => return Err("a throw".into()),
            Flow::Table(..) => return Err("a branch table".into()),
        }
        Ok(false)
    }

    pub(super) fn block(&self, pc: usize) -> Result<ir::Block, String> {
        self.blocks
            .get(pc)
            .copied()
            .flatten()
            .ok_or_else(|| format!("no block at pc {pc}"))
    }

    /// Returns `register` as the signature returns it; the entry returns status 0.
    pub(super) fn ret(
        &mut self,
        register: Register,
        source: ReturnSource<'_>,
    ) -> Result<(), String> {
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
        let value = match source {
            ReturnSource::Before(frame) => self.operand(Operand::register(register), rep, frame)?,
            ReturnSource::Written => {
                let (variable, _) = homes::var_for(&self.vars[usize::from(register)], rep)
                    .filter(|&(_, home)| home == rep)
                    .ok_or("no matching home for the returned result")?;
                self.builder.use_var(variable)
            }
        };
        code::ret(self.builder, &[value]);
        Ok(())
    }
}
