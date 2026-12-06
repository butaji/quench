//! The record's `Debug`, `Clone` and snapshot impls: how a suspended frame is shown, copied and saved.

use super::*;
use crate::snapshot::{Reader, Snap, SnapshotResult, Writer};

impl std::fmt::Debug for FrameRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameRecord")
            .field("program", &self.program)
            .field("function", &self.function)
            .field("pc", &self.pc)
            .finish_non_exhaustive()
    }
}

impl Clone for FrameRecord {
    fn clone(&self) -> Self {
        Self {
            receiver: self.receiver,
            context: self.context,
            cold: self.cold.as_deref().and_then(|cold| {
                FrameCold {
                    binding_site_pc: None,
                    ..cold.clone()
                }
                .boxed()
            }),
            pc: self.pc,
            env: self.env,
            locals: self.locals.clone(),
            captured: self.captured,
            active_iterators: self.active_iterators.clone(),
            traces_live: self.traces_live,
            suspension_live: self.suspension_live.clone(),
            suspended_epoch: self.suspended_epoch,
            js_jit_skip_entry_once: self.js_jit_skip_entry_once,
            fixed_this: self.fixed_this,
            // A clone runs its own window and plan, so these start unset.
            ..Self::at_rest(self.program, self.function, self.registers.clone())
        }
    }
}

/// A suspended frame as a snapshot records it, field by field; a restored frame traces all
/// its registers (`live_registers`) and starts its run anew on resume.
impl Snap for FrameRecord {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let cold = self.cold();
        self.context.snap(writer)?;
        cold.reflected_parameters.snap(writer)?;
        cold.original_arguments.snap(writer)?;
        self.program.snap(writer)?;
        self.function.snap(writer)?;
        self.pc.snap(writer)?;
        self.env.snap(writer)?;
        self.this().snap(writer)?;
        self.locals.snap(writer)?;
        cold.dynamic_bindings.snap(writer)?;
        match self.live_registers() {
            Some(live) => {
                let mut registers = RegisterFile::from_registers(&self.registers);
                clear_dead_registers(&mut registers, live);
                registers.snap(writer)?;
            }
            None => self.registers.snap(writer)?,
        }
        self.active_iterators.snap(writer)?;
        cold.with_objects.snap(writer)?;
        self.captured.snap(writer)
    }

    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let context = Snap::unsnap(reader)?;
        let mut cold = FrameCold {
            reflected_parameters: Snap::unsnap(reader)?,
            original_arguments: Snap::unsnap(reader)?,
            ..FrameCold::EMPTY
        };
        let (program, function, pc, env) = (
            Snap::unsnap(reader)?,
            Snap::unsnap(reader)?,
            Snap::unsnap(reader)?,
            Snap::unsnap(reader)?,
        );
        let receiver = Value::unsnap(reader)?.to_bits();
        let locals = Snap::unsnap(reader)?;
        cold.dynamic_bindings = Snap::unsnap(reader)?;
        let (registers, active_iterators) = (Snap::unsnap(reader)?, Snap::unsnap(reader)?);
        cold.with_objects = Snap::unsnap(reader)?;
        Ok(Self {
            receiver,
            context,
            cold: cold.boxed(),
            pc,
            env,
            locals,
            active_iterators,
            captured: Snap::unsnap(reader)?,
            ..Self::at_rest(program, function, registers)
        })
    }
}
