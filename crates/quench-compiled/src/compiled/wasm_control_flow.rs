//! Wasm control flow in the emitter: jumps, branches, edges, threaded and unrolled copies, and instructions.

use super::*;

impl Emitter<'_, '_> {
    /// Emit a jump, polling only for the entry transfer or a loop backedge.
    /// Every bytecode control-flow cycle has a backedge, so acyclic edges do
    /// not need an atomic load to preserve cancellation responsiveness.
    pub(super) fn jump(&mut self, target: usize, interrupt_check: bool) {
        if interrupt_check {
            self.interrupt_safepoint();
        }
        let mut block = self.edge(target);
        if self.threading
            && Some(block) == self.blocks[target]
            && let Some(thread) = dispatch_path(self.instructions, self.plan, target)
        {
            block = self.body.core.builder.create_block();
            self.pending.push((block, thread));
        }
        self.goto(quench_runtime::staged::machine::Staged::hand_emit(), block, &[]);
    }

    /// A conditional transfer from `pc`. It checks for an interrupt when
    /// either edge leads to `pc` or before: a loop repeats through one of
    /// them (`JumpI32Zero` passes its targets swapped, so either may be the
    /// one behind). The check sits before the branch so the backedge stays
    /// direct: routing it through a block of its own measured 10% more
    /// CoreMark instructions. A loop latch (a taken target behind the
    /// fallthrough) leaves the loop through a block of its own, so values
    /// only the exit passes (merge arguments) are computed after the loop,
    /// not on every iteration.
    pub(super) fn branch(
        &mut self,
        pc: usize,
        condition: ir::Value,
        target: usize,
        fallthrough: usize,
    ) {
        if self.polls(pc, target) || self.polls(pc, fallthrough) {
            self.interrupt_safepoint();
        }
        let taken = self.edge(target);
        let next = self.edge(fallthrough);
        if target >= fallthrough {
            self.branch_if(quench_runtime::staged::machine::Staged::hand_emit(), condition, (taken, &[]), (next, &[]));
            return;
        }
        let exit = self.body.core.builder.create_block();
        self.branch_if(quench_runtime::staged::machine::Staged::hand_emit(), condition, (taken, &[]), (exit, &[]));
        self.body.core.builder.switch_to_block(exit);
        self.goto(quench_runtime::staged::machine::Staged::hand_emit(), next, &[]);
    }

    /// Whether an edge from `pc` to `target` checks for an interrupt: a back edge does, except
    /// one into a copy of an unrolled body, whose last copy's back edge checks for all.
    pub(super) fn polls(&self, pc: usize, target: usize) -> bool {
        target <= pc && !matches!(self.backedge, Some((header, Some(_))) if header == target)
    }

    /// The block a jump from here to `target` enters: a threaded copy when
    /// a known selector decides a branch table ahead, else the target's.
    fn edge(&mut self, target: usize) -> ir::Block {
        if let Some((redirected, block)) = self.redirect
            && redirected == target
        {
            return block;
        }
        if let Some((header, Some(copy))) = self.backedge
            && header == target
        {
            return copy;
        }
        if self.threading {
            for (selector, value) in self.known.clone() {
                if let Some(block) = self.thread(target, selector, value) {
                    return block;
                }
            }
        }
        self.block(target)
    }

    fn thread(&mut self, target: usize, selector: u16, value: i32) -> Option<ir::Block> {
        let key = (target, selector, value);
        if let Some((_, block)) = self.threads.iter().find(|(known, _)| *known == key) {
            return *block;
        }
        let thread = thread_path(self.instructions, self.plan, target, selector, value);
        let block = thread.map(|thread| {
            let block = self.body.core.builder.create_block();
            self.pending.push((block, thread));
            block
        });
        self.threads.push((key, block));
        block
    }

    /// Emit the threaded copy `thread` into `block`.
    /// Emit the latch at `pc`; at an unrolled loop's latch the back edge enters the first copy
    /// of the body, queued with the rest (`pending_copies`).
    pub(super) fn latch(
        &mut self,
        function: &Function,
        pc: usize,
        instruction: WideInstruction,
    ) -> bool {
        let Some(unrolled) = self.unrolled[pc] else {
            return self.instruction(function, pc, instruction);
        };
        let copies = (1..unrolled.factor)
            .map(|_| self.body.core.builder.create_block())
            .collect::<Vec<_>>();
        for (index, &copy) in copies.iter().enumerate() {
            let next = copies.get(index + 1).copied();
            self.pending_copies.push((copy, unrolled, pc, next));
        }
        self.backedge = Some((unrolled.header, copies.first().copied()));
        let open = self.instruction(function, pc, instruction);
        self.backedge = None;
        open
    }

    /// Emit a copy of the body of the unrolled loop with latch `latch` into `block`: branches
    /// out of the loop leave through the original blocks, and the back edge enters `next`, or
    /// the header from the last copy.
    pub(super) fn emit_unrolled_copy(
        &mut self,
        function: &Function,
        block: ir::Block,
        unrolled: UnrolledLoop,
        latch: usize,
        next: Option<ir::Block>,
    ) {
        self.body.core.builder.switch_to_block(block);
        self.known.clear();
        for pc in unrolled.header..latch {
            let instruction = self.instructions[pc];
            if instruction.op().control_flow_layout() == ControlFlowLayout::ConditionalJump {
                let continuation = self.body.core.builder.create_block();
                self.redirect = Some((pc + 1, continuation));
                self.instruction(function, pc, instruction);
                self.redirect = None;
                self.body.core.builder.switch_to_block(continuation);
                self.known.clear();
            } else {
                self.instruction(function, pc, instruction);
            }
        }
        self.backedge = Some((unrolled.header, next));
        self.instruction(function, latch, self.instructions[latch]);
        self.backedge = None;
    }

    pub(super) fn emit_thread(&mut self, function: &Function, block: ir::Block, thread: &Thread) {
        self.body.core.builder.switch_to_block(block);
        self.interrupt_safepoint();
        for (index, &pc) in thread.path.iter().enumerate() {
            let instruction = self.instructions[pc];
            match instruction.op().control_flow_layout() {
                // A dispatch copy ends in its table, run for real.
                ControlFlowLayout::BranchTable if matches!(thread.end, ThreadEnd::Dispatch) => {
                    self.instruction(function, pc, instruction);
                }
                // The path continues at the jump's target, or the table's
                // case: nothing to emit.
                ControlFlowLayout::Jump | ControlFlowLayout::BranchTable => {}
                ControlFlowLayout::ConditionalJump => {
                    if decided_branch(instruction, thread.selector, thread.value).is_some() {
                        continue;
                    }
                    let next = thread.path[index + 1];
                    let continuation = self.body.core.builder.create_block();
                    self.redirect = Some((next, continuation));
                    self.instruction(function, pc, instruction);
                    self.redirect = None;
                    self.body.core.builder.switch_to_block(continuation);
                }
                _ => {
                    self.instruction(function, pc, instruction);
                }
            }
        }
        let (ThreadEnd::Case(target) | ThreadEnd::Exit(target)) = thread.end else {
            return;
        };
        let target = self.block(target);
        self.goto(quench_runtime::staged::machine::Staged::hand_emit(), target, &[]);
    }

    /// Emit the instruction at `pc`; returns whether control falls through.
    fn instruction(
        &mut self,
        function: &Function,
        pc: usize,
        instruction: WideInstruction,
    ) -> bool {
        let step = Step::of(instruction.op(), instruction.imm())
            .expect("planned instructions have a denotation");
        let plan = self.plan;
        self.roots = &plan.references[pc];
        self.pc = pc;
        quench_runtime::staged::wasm_step::dispatch(
            &mut UjitTier {
                emitter: self,
                function,
            },
            pc,
            instruction,
            step,
        )
    }
}
