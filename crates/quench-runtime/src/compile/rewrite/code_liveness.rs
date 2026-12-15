use super::*;

/// The liveness of a function's code as it stands: each instruction's transfer masks and the
/// registers live before it.
pub(super) struct CodeLiveness {
    pub(super) transfers: Vec<(RegisterSet, RegisterSet)>,
    pub(super) live: Vec<RegisterSet>,
    /// The code's successor table, which in-place `Move` and producer rewrites leave intact.
    pub(super) successors: crate::bytecode::Successors,
}

/// What a pass hands the next about the code as it stands. A pass that leaves the code
/// unchanged hands on its liveness; one that rewrites instructions in place, or only drops
/// `Nop`s, hands on the transfer masks, which depend on each instruction alone and are
/// updated for the instructions it changed, so the next pass derives only the live sets.
pub(super) enum CodeFacts {
    Live(CodeLiveness),
    Transfers(Vec<(RegisterSet, RegisterSet)>),
}

impl CodeFacts {
    /// Recycles the tables of the facts a pass chain ends with into `scratch`.
    pub(super) fn recycle(self, scratch: &mut CompileScratch) {
        match self {
            CodeFacts::Live(analysis) => analysis.recycle(scratch),
            CodeFacts::Transfers(transfers) => scratch.recycle_transfers(transfers),
        }
    }
}

impl CodeLiveness {
    /// The liveness `current` hands on or completes, otherwise derived from the code, with its
    /// transfer and successor tables taken from `scratch`.
    pub(super) fn of(
        current: &mut Option<CodeFacts>,
        function: &BcFunction,
        methods: &(impl liveness::MethodArguments + ?Sized),
        field_sites: &[FieldSite],
        superinstructions: &[Superinstruction],
        scratch: &mut CompileScratch,
    ) -> Option<Self> {
        let transfers = match current.take() {
            Some(CodeFacts::Live(analysis)) => return Some(analysis),
            Some(CodeFacts::Transfers(transfers)) => {
                debug_assert!(
                    liveness::transfers(function, methods, field_sites, superinstructions)
                        .is_some_and(|derived| derived == transfers),
                    "handed-on transfer masks match the code"
                );
                transfers
            }
            None => fresh_transfers(function, methods, field_sites, superinstructions, scratch)?,
        };
        let mut successors = std::mem::take(&mut scratch.successors);
        successors.refill(function);
        let live = liveness::analyze_wide_with(function, &transfers, &successors, scratch);
        Some(Self {
            transfers,
            live,
            successors,
        })
    }

    /// Keeps this analysis's tables as the buffers of the next one.
    pub(super) fn recycle(self, scratch: &mut CompileScratch) {
        scratch.recycle_transfers(self.transfers);
        scratch.recycle_successors(self.successors);
    }

    /// Updates the facts for one span `coalesce_distant_producer_moves` coalesced. A span is a
    /// block (one entry, falling through, under handlers that read neither register) where
    /// nothing between the producer and the move touches either register, so only the live
    /// sets after the producer change:
    /// `src` is no longer read there and `dst` holds the value instead, live up to the move
    /// exactly when it is live after it. The producer's own live set is unchanged.
    pub(super) fn coalesce(
        &mut self,
        span: &CoalescedSpan,
        function: &BcFunction,
        methods: &(impl liveness::MethodArguments + ?Sized),
        field_sites: &[FieldSite],
        superinstructions: &[Superinstruction],
    ) {
        for live in &mut self.live[span.producer + 1..=span.target] {
            *live = (*live & !span.source) | span.destination_out;
        }
        update_transfers(
            &mut self.transfers,
            &[span.producer, span.target],
            function,
            methods,
            field_sites,
            superinstructions,
        );
    }

    /// The facts to hand on after the instructions at `changed` were rewritten in place.
    pub(super) fn rewritten(
        self,
        changed: &[usize],
        function: &BcFunction,
        methods: &(impl liveness::MethodArguments + ?Sized),
        field_sites: &[FieldSite],
        superinstructions: &[Superinstruction],
    ) -> CodeFacts {
        let mut transfers = self.transfers;
        update_transfers(
            &mut transfers,
            changed,
            function,
            methods,
            field_sites,
            superinstructions,
        );
        CodeFacts::Transfers(transfers)
    }
}

/// Re-derives the transfer masks of the instructions at `changed`, which were rewritten in place.
pub(super) fn update_transfers(
    transfers: &mut [(RegisterSet, RegisterSet)],
    changed: &[usize],
    function: &BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
) {
    for &pc in changed {
        let instruction = function.widened(function.code[pc]);
        transfers[pc] = liveness::transfer(instruction, methods, field_sites, superinstructions);
    }
}

/// Retargets each unconditional jump whose destination is another unconditional jump to the
/// end of that chain. Only `Jump` sources are threaded: it is the back-edge collection safepoint,
/// so every retargeted back edge still collects.
pub(super) fn thread_jumps(function: &mut BcFunction) {
    let length = function.code.len();
    for pc in 0..length {
        let mut instruction = function.code[pc];
        if instruction.op() != JUMP || instruction.is_wide() {
            continue;
        }
        let mut target = instruction.jump_target();
        // A chain longer than the function is a cycle of jumps; any member is equivalent.
        for _ in 0..length {
            match function.code.get(target as usize) {
                Some(next)
                    if next.op() == JUMP && !next.is_wide() && next.jump_target() != target =>
                {
                    target = next.jump_target();
                }
                _ => break,
            }
        }
        if target != instruction.jump_target() && instruction.try_set_jump_target(target) {
            function.code[pc] = instruction;
        }
    }
}

/// Folds a truthiness branch over a forward unconditional jump into one inverted branch:
/// `JumpTrue a, L; Jump M; L:` becomes `JumpFalse a, M` (and symmetrically). The skipped `Jump`
/// becomes a `Nop` that compaction removes; it must be unreachable except by fallthrough, and
/// must not be a back edge, which is the collection safepoint that `thread_jumps` preserves.
pub(super) fn invert_branches_over_jumps(function: &mut BcFunction) {
    let protected = protected_positions(
        &function.code,
        &function.wide,
        &function.handlers,
        function.parameter_end_pc,
        &function.binding_sites,
    );
    for pc in 0..function.code.len().saturating_sub(1) {
        let skipped_pc = pc + 1;
        let (branch, skipped) = (function.code[pc], function.code[skipped_pc]);
        if branch.is_wide() || skipped.is_wide() {
            continue;
        }
        let Some(inverted) = NEGATED_JUMPS[branch.op() as usize] else {
            continue;
        };
        if protected.contains(skipped_pc)
            || skipped.op() != JUMP
            || branch.jump_target() as usize != skipped_pc + 1
            || skipped.jump_target() as usize <= skipped_pc
        {
            continue;
        }
        let target = skipped.jump_target();
        function.code[pc] = Instr::new(
            inverted,
            branch.register_a(),
            Register::from_raw(0),
            Register::from_raw(0),
            target,
        );
        function.code[skipped_pc] = Instr::new(
            NOP,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
    }
}

/// The producer a `Move` at `target` of a register in `pair` coalesces with: the nearest
/// instruction before it that reads or writes either register, when everything from it to
/// the move is one basic block (no instruction after it is a jump target or handler boundary,
/// and none from it to the move leaves the block).
pub(super) fn block_producer(
    function: &BcFunction,
    protected: &crate::bitset::BitSet,
    transfers: &[(RegisterSet, RegisterSet)],
    target: usize,
    pair: RegisterSet,
) -> Option<usize> {
    for pc in (0..target).rev() {
        if protected.contains(pc + 1) {
            return None;
        }
        let instruction = function.widened(function.code[pc]);
        if !instruction.op().control_flow_layout().only_falls_through()
            || instruction.returns_from_frame()
        {
            return None;
        }
        let (read, written) = transfers[pc];
        if (read | written) & pair != 0 {
            return Some(pc);
        }
    }
    None
}

/// A `src = producer; ...; dst = Move src` that `coalesce_distant_producer_moves` turned into
/// `dst = producer; ...; Nop`, with the bit of `src` and the bit of `dst` if live after the move.
pub(super) struct CoalescedSpan {
    pub(super) producer: usize,
    pub(super) target: usize,
    pub(super) source: RegisterSet,
    pub(super) destination_out: RegisterSet,
}

/// `instruction` reading register `to` wherever a register, operand or field-base field reads
/// `from`; `None` when a rewritten field does not fit the packed form.
pub(super) fn substitute_register_read(
    instruction: Instr,
    from: Register,
    to: Register,
) -> Option<Instr> {
    let op = instruction.op();
    let fields = InstructionField::ALL.iter().map(|&field| {
        let value = instruction.field_value(field);
        match op.field_layout(field) {
            FieldLayout::Register if Register::from_raw(value) == from => to.raw(),
            layout
                if layout.is_operand_field() && Operand(value).register_index() == Some(from) =>
            {
                Operand::register(to).0
            }
            FieldLayout::FieldBase if FieldBase(value).register_index() == Some(from) => to.raw(),
            _ => value,
        }
    });
    let [a, b, c] = <[u16; 3]>::try_from(fields.collect::<Vec<_>>())
        .ok()?
        .map(Register::from_raw);
    Instr::try_new(op, a, b, c, instruction.imm())
}
