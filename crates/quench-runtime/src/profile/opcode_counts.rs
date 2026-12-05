//! Execution profiling: opcode counts.

use super::*;

impl Profile {
    #[cfg(not(feature = "profile-aggregate"))]
    #[inline(always)]
    pub fn function(&mut self, _program: u32, _id: usize) {}

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn opcode(&mut self, opcode: usize, frame: usize, program: u32, function: u32, pc: usize) {
        self.site(program, function, pc);
        increment_program_counter(&mut self.dispatched_opcodes, program, opcode);
        increment_program_counter(&mut self.opcodes, program, opcode);
        let pair_count = crate::bytecode::Op::COUNT * crate::bytecode::Op::COUNT;
        ensure_program_counter(&mut self.pairs, program, pair_count);
        if self.last_locations.len() <= frame {
            self.last_locations.resize(frame + 1, None);
            self.prior_locations.resize(frame + 1, None);
        }
        self.record_triple(frame, program, function, pc);
        self.record_pair(frame, program, function, pc, opcode);
        self.prior_locations[frame] = self.last_locations[frame];
        self.last_locations[frame] = Some((program, function, pc, opcode));
        #[cfg(feature = "profile-trace")]
        if self.trace.len() < 4_000_000 {
            self.trace.extend_from_slice(&(opcode as u32).to_le_bytes());
        }
    }

    /// Counts the triple of dispatches ending at `pc` in frame `frame`, when the two before it are physically
    /// adjacent in the same function.
    #[cfg(feature = "profile-aggregate")]
    fn record_triple(&mut self, frame: usize, program: u32, function: u32, pc: usize) {
        if let (
            Some((prior_program, prior_function, prior_pc, _)),
            Some((last_program, last_function, last_pc, _)),
        ) = (self.prior_locations[frame], self.last_locations[frame])
            && prior_program == program
            && last_program == program
            && prior_function == function
            && last_function == function
            && prior_pc + 1 == last_pc
            && last_pc + 1 == pc
        {
            *self
                .triple_sites
                .entry((program, function, prior_pc as u32))
                .or_default() += 1;
        }
    }

    /// Counts the pair of dispatches ending at `pc` with `opcode` in frame `frame`, when the one before it is
    /// physically adjacent in the same function.
    #[cfg(feature = "profile-aggregate")]
    fn record_pair(&mut self, frame: usize, program: u32, function: u32, pc: usize, opcode: usize) {
        if let Some((last_program, last_function, last_pc, last_opcode)) =
            self.last_locations[frame]
            && last_program == program
            && last_function == function
            && last_pc + 1 == pc
        {
            let pair = last_opcode * crate::bytecode::Op::COUNT + opcode;
            self.pairs[program as usize][pair] += 1;
            *self
                .pair_sites
                .entry((program, function, last_pc as u32))
                .or_default() += 1;
        }
    }

    #[cfg(not(feature = "profile-aggregate"))]
    #[inline(always)]
    pub fn opcode(&mut self, _opcode: usize) {}
}
