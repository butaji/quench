//! Forwarding proofs that read the closed projection’s per-instruction snapshots.
use super::{AbstractFrame, Effect, Flow, Slot};
use crate::staged::abstract_program::{self, Post, Reaching};

impl Flow<'_> {
    pub(super) fn project_snapshot(
        &mut self,
        pc: usize,
        frame: &mut AbstractFrame,
        reaching: &mut Reaching,
        post: &mut Option<Post>,
    ) {
        if self.code[pc].op() == crate::bytecode::Op::GetIndex
            && let Some((dst, value)) = abstract_program::Readback::forward(
                self.stage.get_mut(), self.code, &self.before, &self.blocks.leaders, pc,
            )
        {
            frame.slots[dst.index()] = value;
            frame.present = None;
        }
        if self.code[pc].op() == crate::bytecode::Op::GetIndex
            && let Some((slot, effect)) = self.counted_element(pc).or_else(|| {
                let start = self.blocks.ranges[self.blocks.block_of[pc]].start.max(self.entry.at.1 as usize);
                let (_, _, calls) = self.program.as_ref()?;
                calls.argument_element(self.stage.get_mut(), self.context, &self.code[start..=pc], &self.before[start..=pc])
            })
        {
            frame.slots[self.code[pc].register_a().index()] = slot;
            frame.present = None;
            self.before[pc].as_mut().unwrap().effect = Some(effect);
        }
        // Every instance crosses this store before it can be observed.
        // Only the initialization is shared. Each read still checks
        // the receiver semantics and joins subsequent writes.
        use crate::bytecode::Op;
        if matches!(self.code[pc].op(), Op::SetField | Op::SetFieldStrict)
            && pc > self.entry.at.1 as usize && !self.blocks.leaders.contains(pc)
            && let Some(Effect::EmptyRecord(site)) = self.before[pc - 1].as_ref().and_then(|r| r.effect)
            && self.code[pc - 1].op() == Op::MakeObject
            && self.code[pc - 1].defined_register() == Some(self.code[pc].register_b())
            && let Some(Effect::Field { base, atom, access: crate::staged::abstract_frame::Access::Store(_) }) =
                self.before[pc].as_ref().and_then(|r| r.effect)
        {
            self.stage.get_mut().initial_assignment(base, site, atom);
        }
        self.initial_field(pc, frame, reaching);
        self.method_effects(pc, frame, post);
        if let Some(proof) = reaching.step(
            self.stage.get_mut(),
            self.entry.at.0,
            pc,
            self.code,
            &self.before,
        ) {
            proof.apply(&mut frame.slots);
        }
    }

    fn method_effects(&mut self, pc: usize, frame: &mut AbstractFrame, post: &mut Option<Post>) {
        let Some((_, _, calls)) = self.program.as_ref() else {
            return;
        };
        let Some(Some(row)) = self.before.get(pc) else {
            return;
        };
        if let Some(effect) = post.take() {
            *post = effect.step(calls, self.stage.get_mut(), self.code[pc], row, frame);
        }
        if let Some(Effect::Direct(id)) = row.effect {
            *post = calls.post(
                self.stage.get_mut(),
                self.code,
                &self.before,
                &self.blocks.leaders,
                pc,
                self.context,
                id,
            );
        }
    }

    fn initial_field(&mut self, pc: usize, frame: &mut AbstractFrame, reaching: &Reaching) {
        if self.code[pc].op() != crate::bytecode::Op::GetField || self.stage.get_mut().escaped() {
            return;
        }
        let previous;
        // Argument setup may precede the first field projection. The
        // reaching proof checks each intervening row for interference.
        let entry = self.blocks.ranges[self.blocks.block_of[pc]].start;
        let reaching = if entry >= 2 && entry - 2 >= self.entry.at.1 as usize
            && self.blocks.block_of[entry - 2] == self.blocks.block_of[entry - 1]
            && self.code[entry - 1].op() == crate::bytecode::Op::JumpBinaryFalse
            && super::linear(self.blocks, self.code, &self.before, entry) {
            let start = self.blocks.ranges[self.blocks.block_of[entry - 1]].start;
            previous = Reaching::new(start.max(self.entry.at.1 as usize));
            &previous
        } else { reaching };
        let value = reaching
            .initial(
                self.stage.get_mut(),
                self.entry.at.0,
                self.context,
                pc,
                self.code,
                &self.before,
            )
            .or_else(|| {
                let (set, _, _) = self.program.as_ref()?;
                let (owner, entry) = self.entry.at;
                Reaching::isolated(self.stage.get_mut(), owner, entry as usize, set.function(owner).0,
                    self.blocks, pc, self.code, &self.before)
            })
            .or_else(|| {
                let (_, _, calls) = self.program.as_ref()?;
                let start = entry.max(self.entry.at.1 as usize);
                calls.argument_result(self.stage.get_mut(), self.context, &self.code[start..=pc], &self.before[start..=pc])
            })
            .or_else(|| {
                use crate::typed_ir::Type;
                use quench_edge::Lattice;
                if pc != entry || pc <= self.entry.at.1 as usize { return None }
                let dst = self.code[pc].defined_register()?;
                if frame.slots[dst.index()].ty.meet(Type::NULLISH) == Type::NEVER { return None }
                let at = super::Bypass::assignment(self.blocks, self.code, &self.before, self.entry.at.1 as usize, pc)?;
                Reaching::initialized(self.stage.get_mut(), at, pc, self.code, &self.before)
            })
            .or_else(|| self.fresh_field(pc, frame))
            .or_else(|| self.counted_field(pc, frame));
        if let Some((dst, value)) = value {
            frame.slots[dst.index()] = value;
            frame.present = None;
        }
    }

    // Restrict selection to the observed prefix, even on a revisit.
    pub(super) fn selected_start(&mut self, pc: usize) -> Option<usize> {
        abstract_program::EntryPath::start(
            self.stage.get_mut(), self.context, &self.before, self.code[..=pc].iter().copied(),
        )
    }

    #[cold]
    fn receiver_field(
        &mut self,
        pc: usize,
        frame: &AbstractFrame,
    ) -> Option<(crate::bytecode::Register, Slot)> {
        let path = self.guarded.at(pc, self.code, self.context)?;
        let start = self.selected_start(pc)?;
        let (set, _, calls) = self.program.as_ref()?;
        let stage = self.stage.get_mut();
        if (1..=2).contains(&(pc - start))
            && let Some(entry) = self.before[start].as_ref()
            && let Some(proof) = calls.guarded_store(stage, self.code, start, entry, &frame.stored, set, self.entry.at.0)
            && let Some((at, value)) = proof.bound
            && at == pc
        {
            let constant = super::super::abstract_host::numbers::exact_number(value)?;
            self.before[pc].as_mut()?.effect = Some(Effect::Constant(constant));
            return Some((self.code[pc].register_a(), value))
        }
        if matches!(
            self.code[pc].field_lookup(),
            Some(crate::bytecode::FieldLookup::Site(_))
        ) {
            return abstract_program::nested_field(
                stage,
                set,
                self.entry.at.0,
                calls,
                path,
                &mut self.before,
                &frame.stored,
            );
        }
        abstract_program::entry_field(calls, stage, path, &self.before, &frame.stored)
    }

    fn fresh_field(
        &mut self,
        pc: usize,
        frame: &AbstractFrame,
    ) -> Option<(crate::bytecode::Register, Slot)> {
        if let Some(read) = self.receiver_field(pc, frame) {
            return Some(read);
        }
        let (_, _, calls) = self.program.as_ref()?;
        if pc == 0 || self.blocks.leaders.contains(pc) {
            return None;
        }
        let rows = self.before.get(pc - 1..=pc)?;
        calls.initial_read(
            self.stage.get_mut(),
            self.entry.at.0,
            pc - 1,
            [self.code[pc - 1], self.code[pc]],
            [&rows[0], &rows[1]],
        )
    }
}
