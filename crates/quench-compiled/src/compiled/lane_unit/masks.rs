//! The liveness of a lane unit's registers: the mask of each origin, and the liveness solved over the unit's own graph.
use super::*;
use quench_runtime::compile::liveness::{RegisterMasks, RegisterSet, analyze_graph, register_bit};

impl Unit {
    /// The mask of each origin of the unit, then the caller's mask past its last instruction (`end`).
    pub(super) fn origin_mask_table(
        &self,
        program: &quench_runtime::ResidualProgram,
        caller_masks: &quench_runtime::compile::liveness::RegisterMasks,
    ) -> Option<Vec<RegisterSet>> {
        let (suspended, callees) = self.frame_masks(program, caller_masks)?;
        let mut masks = self.origin_masks(caller_masks, &suspended, &callees)?;
        masks.push(caller_masks.get(self.end as usize)?);
        Some(masks)
    }

    /// The liveness of the unit's instructions over the origins' `masks`: each instruction's transfer, the
    /// definitions of the call markers, and the returning instructions that continue at `terminal`.
    pub(super) fn live_masks(
        &self,
        program: &quench_runtime::ResidualProgram,
        masks: Vec<RegisterSet>,
        terminal: Option<usize>,
    ) -> RegisterMasks {
        let mut transfers: Vec<_> = self
            .instructions
            .iter()
            .map(|instruction| {
                quench_runtime::compile::liveness::transfer(
                    *instruction,
                    program,
                    &program.field_sites,
                    &program.superinstructions,
                )
            })
            .collect();
        // A marker defines its callee's registers: call admission binds every one.
        for (frame, pc) in self.frames.iter().zip(&self.markers) {
            transfers[*pc].1 = (0..frame.registers)
                .fold(RegisterSet::default(), |mask, register| {
                    mask | register_bit(frame.base.offset(register))
                });
        }
        let (starts, successors, returning) = self.successor_graph(terminal);
        // A returning instruction continues at the function's terminal `Return` where it has one, whose
        // register then holds its value; otherwise it completes the activation.
        if let Some(terminal) = terminal {
            for pc in returning {
                transfers[pc].1 |= register_bit(self.instructions[terminal].register_a());
            }
        }
        let live = analyze_graph(&transfers, &starts, &successors, &[], |pc| masks[pc]);
        RegisterMasks::new(live)
    }

    /// The masks of each frame: the registers its suspended caller keeps across its call, and the
    /// callee's own root masks.
    fn frame_masks<'a>(
        &self,
        program: &'a quench_runtime::ResidualProgram,
        caller_masks: &'a quench_runtime::compile::liveness::RegisterMasks,
    ) -> Option<(
        Vec<quench_runtime::compile::liveness::RegisterSet>,
        Vec<&'a quench_runtime::compile::liveness::RegisterMasks>,
    )> {
        use quench_runtime::compile::liveness::{RegisterSet, register_bit};
        let mut suspended: Vec<RegisterSet> = Vec::with_capacity(self.frames.len());
        let mut callees = Vec::with_capacity(self.frames.len());
        for frame in &self.frames {
            let (parent, outer) = match frame.parent {
                None => (caller_masks, RegisterSet::default()),
                Some(parent) => (callees[parent], suspended[parent]),
            };
            let call = frame.call as usize;
            let around = parent.get(call)?
                | (parent.get(call + 1).unwrap_or_default()
                    & !frame.result.map_or_else(RegisterSet::default, |result| {
                        register_bit(quench_runtime::bytecode::Register::from_raw(
                            result.raw() - frame.parent_base(&self.frames).raw(),
                        ))
                    }));
            suspended.push(outer | around.checked_shl(u32::from(frame.parent_base(&self.frames).raw()))?);
            callees.push(
                program
                    .register_root_masks(frame.target.function)
                    .filter(|masks| !masks.is_windowed())?,
            );
        }
        Some((suspended, callees))
    }

    /// The mask of each origin: the caller's own, or an inlined instruction's within its frame.
    fn origin_masks(
        &self,
        caller_masks: &quench_runtime::compile::liveness::RegisterMasks,
        suspended: &[quench_runtime::compile::liveness::RegisterSet],
        callees: &[&quench_runtime::compile::liveness::RegisterMasks],
    ) -> Option<Vec<quench_runtime::compile::liveness::RegisterSet>> {
        self.origins
            .iter()
            .map(|origin| match *origin {
                Origin::Caller(pc) => caller_masks.get(pc as usize),
                Origin::Inlined { frame, pc } => Some(
                    suspended[frame]
                        | callees[frame]
                            .get(pc as usize)?
                            .checked_shl(u32::from(self.frames[frame].base.raw()))?,
                ),
            })
            .collect::<Option<Vec<_>>>()
    }

    /// The successor table of the instructions: their starts and successors, and the returning
    /// instructions that continue at `terminal` (when there is one).
    fn successor_graph(&self, terminal: Option<usize>) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
        let mut starts = Vec::with_capacity(self.instructions.len() + 1);
        let mut successors = Vec::new();
        let mut returning = Vec::new();
        for (pc, instruction) in self.instructions.iter().enumerate() {
            starts.push(successors.len());
            if instruction.returns_from_frame() {
                if let Some(terminal) = terminal {
                    returning.push(pc);
                    successors.push(terminal);
                }
                continue;
            }
            if let Some(frame) = self.markers.iter().position(|marker| *marker == pc) {
                successors.extend(self.frames[frame].alternative);
            }
            // The one successor table: a branch table continues at every one of its entries.
            quench_runtime::bytecode::for_each_instruction_successor(
                pc,
                *instruction,
                |successor| successors.push(successor),
            );
        }
        starts.push(successors.len());
        (starts, successors, returning)
    }
}
