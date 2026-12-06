use super::liveness::{RegisterSet, register_bit};
use super::*;
use crate::bytecode::{
    ControlFlowLayout, FieldLayout, ImmediateRole, InstructionField, OPCODE_COUNT,
    Superinstruction, Traits, WideInstruction, negated_jump, op_table, row_ops, strict_variant,
    the_op, widen,
};
mod copies;
use copies::forward_move_sources;
use dead_moves::*;
mod transfers;
use transfers::fresh_transfers;
mod coalesce;
mod dead_moves;
mod loop_constants;
mod once;
pub(super) use crate::bytecode::OpSet;
use coalesce::coalesce_distant_producer_moves;
pub(super) use loop_constants::hoist_loop_constants;
use once::{rewrite_once, rewrite_super_window};

/// The one op each role names, derived from the catalog. The rewriter spells its ops by role,
/// never by name: `NOP` is the filler of removed instructions, `MOVE` the register copy.
pub(super) const NOP: Op = the_op(Traits::NO_OP);
const MOVE: Op = the_op(Traits::REGISTER_COPY);
const RETURN: Op = the_op(Traits::RETURN_VALUE);
pub(super) const JUMP: Op = the_op(Traits::UNCONDITIONAL_JUMP);
const JUMP_BINARY_FALSE: Op = the_op(Traits::FUSED_BINARY_JUMP);
const SUPER_CONST_ARRAY_OBJECT2: Op = the_op(Traits::FUSED_CONST_ARRAY_OBJECT2);
/// The `[MakeConstArray, Binary, Binary, MakeObject2]` window `SUPER_CONST_ARRAY_OBJECT2` fuses,
/// in order, each element named by its trait.
pub(super) const CONST_ARRAY_OBJECT2: [Op; 4] = [
    the_op(Traits::CONST_ARRAY_OBJECT2_HEAD),
    the_op(Traits::CONST_ARRAY_OBJECT2_OPERAND),
    the_op(Traits::CONST_ARRAY_OBJECT2_OPERAND),
    the_op(Traits::CONST_ARRAY_OBJECT2_TAIL),
];
/// Each jump's opposite-polarity twin (`JumpTrue` and `JumpFalse`), and each sloppy property store's
/// strict form, both derived from the rows' traits and encodings.
const NEGATED_JUMPS: [Option<Op>; OPCODE_COUNT] = op_table!(None, op => negated_jump(op));
const STRICT_VARIANTS: [Option<Op>; OPCODE_COUNT] = op_table!(None, op => strict_variant(op));

macro_rules! fusion_recipes {
    ($($recipe:ident => $handler:expr;)+) => {
        #[derive(Clone, Copy)]
        enum Recipe { $($recipe),+ }

        fn apply_recipe(
            recipe: Recipe,
            first: Instr,
            second: Instr,
            fields: &mut SiteTable<'_, FieldSite>,
        ) -> Option<Instr> {
            match recipe {
                $(Recipe::$recipe => ($handler)(first, second, fields)),+
            }
        }
    };
}

// Ordered recipe entries are the complete overlap and semantic policy. The
// macro derives recipe identity, pattern rows, and recipe dispatch together.
// An empty pattern list means the recipe's pairs are derived from the opcode rows
// (`rules_for`), never listed by hand.
fusion_recipes! {
    // Derived: a `CONSTANT_PRODUCERS` op, then an op whose B and C are `Operand` slots
    // (`CONSTANT_LEFT_SITES`). Left is tried before right, as the listed pairs were.
    ConstantLeft =>
        |first: Instr, mut second: Instr, _: &mut SiteTable<'_, FieldSite>| {
            let result = first.result_register();
            let constant = Operand::constant(first.constant_index() as u32)?;
            if second.operand_b().register_index() != Some(result) { return None; }
            second.set_operand_b(constant)?;
            if second.operand_c().register_index() == Some(result) {
                second.set_operand_c(constant)?;
            }
            Some(second)
        };
    // Derived: a `CONSTANT_PRODUCERS` op, then any op whose C is an `Operand` (`CONSTANT_RIGHT_SITES`).
    ConstantRight =>
        |first: Instr, mut second: Instr, _: &mut SiteTable<'_, FieldSite>| {
            if second.operand_c().register_index() != Some(first.result_register()) { return None; }
            second.set_operand_c(Operand::constant(first.constant_index() as u32)?)?;
            Some(second)
        };
    // Derived: a `FRAME_LOCAL_STORE` op, then a `FRAME_LOCAL_LOAD` op of the same slot. The slot
    // check stays here, a per-instruction condition.
    StoreLoadLocal =>
        |mut first: Instr, second: Instr, _: &mut SiteTable<'_, FieldSite>| {
            if first.optional_register_b().is_some() || first.local_slot() != second.local_slot() { return None; }
            first.set_optional_register_b(Some(second.result_register()));
            Some(first)
        };
    // Derived: a `LOCAL_READERS` op, then a `FIELD_LOOKUPS` op reading its result as the base.
    LocalField =>
        |first: Instr, mut second: Instr, _: &mut SiteTable<'_, FieldSite>| {
            if first.numeric_local_store_target().is_some() || second.writes_current_this() {
                return None;
            }
            let crate::bytecode::FieldLookup::Atom { base, .. } = second.field_lookup()? else {
                return None;
            };
            if base.register_index() != Some(first.result_register()) {
                return None;
            }
            let local = u16::try_from(first.local_slot()).ok()?;
            // A local past the packed field domain keeps the pair.
            second.try_set_b(crate::bytecode::FieldBase::local(local)?.0)?;
            Some(second)
        };
    // Derived like `ReturnResult`: every op whose row writes one plain result (`plain_producer`).
    ProducerMove => |mut first: Instr, second: Instr, _: &mut SiteTable<'_, FieldSite>| {
        if second.register_b() != first.result_register() { return None; }
        first.set_result_register(second.result_register());
        Some(first)
    };
    // Derived: a `BINARY_RESULT` op, then a `JUMPS_ON_FALSE` op. The comparison-only condition is a
    // property of the operator (`fuses_with_jump_operator`), a per-instruction check kept here.
    BinaryJumpFalse =>
        |first: Instr, second: Instr, _: &mut SiteTable<'_, FieldSite>| {
            if first.result_register() != second.register_a() { return None; }
            // Only a comparison fuses (`ast::fuses_with_jump`): an arithmetic or bitwise
            // result stays a Number row whose truthiness the jump tests.
            if !super::ast::fuses_with_jump_operator(first.binary_operator()) { return None; }
            Some(Instr::new(
                JUMP_BINARY_FALSE,
                first.binary_operator() as u16,
                first.operand_b().0,
                first.operand_c().0,
                second.jump_target(),
            ))
        };
    // Its pairs are derived, not listed: every op whose row declares a returnable result
    // (`ResultLayout::allows_return`) followed by the `Return` of that result (`rules_for`).
    ReturnResult => |mut first: Instr, second: Instr, _: &mut SiteTable<'_, FieldSite>| {
        if first.result_register() != second.register_a() { return None; }
        first.set_returns_from_frame();
        Some(first)
    };
    // Derived: a `ReturnableAndThis` op (`allows_this_write`, which is `GetField` alone), then a
    // `THIS_FIELD_SINK` op. `SetThisFieldStrict` is untagged, so a strict store stays a separate op.
    GetSetThis =>
        |mut first: Instr, second: Instr, fields: &mut SiteTable<'_, FieldSite>| {
            if first.result_register() != second.register_a() { return None; }
            let sink = (second.atom_index(), second.cache_site_index());
            match first.field_lookup()? {
                // A nested read sinks only where the lane's sinking row answers it; measured on richards, most
                // sinks took the general read and store (`row_get_field_sink`), so the pair stays two rows.
                crate::bytecode::FieldLookup::Site(_) if !SINK_NESTED_READS => return None,
                crate::bytecode::FieldLookup::Site(index) => {
                    let site = fields.get_mut(index)?;
                    if site.sink.is_some() { return None; }
                    site.sink = Some(sink);
                }
                // A one-hop read keeps its own row and the store its own: the lane's sinking row plans
                // only a nested read's two hops (`NESTED_SITE`), so a one-hop sink took the general
                // read and store every time.
                crate::bytecode::FieldLookup::Atom { .. } => return None,
            }
            first.set_this_result();
            Some(first)
        };
}

/// Whether `GetSetThis` fuses a nested read (`FieldLookup::Site`) with its store.
const SINK_NESTED_READS: bool = false;

pub(super) fn apply(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &mut SiteTable<'_, Superinstruction>,
    scratch: &mut CompileScratch,
) {
    let input = function.code.len();
    thread_jumps(function);
    invert_branches_over_jumps(function);
    let mut changed_passes = 0;
    while rewrite_super_window(function, superinstructions) {
        changed_passes += 1;
    }
    // Each pass hands the liveness of the code it leaves unchanged to the next.
    let mut liveness = None;
    changed_passes += run_later_passes(
        function,
        methods,
        field_sites,
        superinstructions,
        &mut liveness,
        scratch,
    );
    if let Some(facts) = liveness {
        facts.recycle(scratch);
    }
    trace_rewrite(input, function, changed_passes);
}

/// The three passes after the window rewrite, each handing its liveness to the next; returns how
/// many of them changed the code.
fn run_later_passes(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &mut SiteTable<'_, Superinstruction>,
    liveness: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> usize {
    let mut changed = 0;
    changed += usize::from(coalesce_distant_producer_moves(
        function,
        methods,
        field_sites.as_slice(),
        superinstructions.as_slice(),
        liveness,
        scratch,
    ));
    changed += usize::from(forward_move_sources(
        function,
        methods,
        field_sites.as_slice(),
        superinstructions.as_slice(),
        liveness,
        scratch,
    ));
    changed += usize::from(rewrite_once(
        function,
        methods,
        field_sites,
        superinstructions.as_slice(),
        liveness,
        scratch,
    ));
    changed
}

/// The rewrite's trace record of `input` instructions in and `function` out, when that channel is on.
fn trace_rewrite(input: usize, function: &BcFunction, changed_passes: usize) {
    if crate::trace::Channel::Rewrite.on() {
        eprintln!(
            "{{\"kind\":\"quench-rewrite\",\"input\":{input},\"output\":{},\"changed_passes\":{changed_passes},\"scans\":{}}}",
            function.code.len(),
            changed_passes + 1
        );
    }
}

/// Coalesces the copies frame-register promotion leaves: each promoted load or store of a
/// local becomes a `Move` beside the instruction that produces or consumes its value. The
/// same producer and consumer coalescing as `apply` folds them away, one round of each, as
/// `apply` makes its own: later rounds' code saved less run time than their compile cost.
pub(super) fn coalesce_promoted_moves(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    scratch: &mut CompileScratch,
) {
    // The `Nop`s the passes leave in place are dropped by the one compaction `lower_settled` ends with.
    let mut liveness = None;
    coalesce_distant_producer_moves(
        function,
        methods,
        field_sites,
        superinstructions,
        &mut liveness,
        scratch,
    );
    remove_superseded_moves(
        function,
        methods,
        field_sites,
        superinstructions,
        &mut liveness,
        scratch,
    );
    if let Some(facts) = liveness {
        facts.recycle(scratch);
    }
}

/// The copy forwarding and dead-move removal that follow the producer coalescing, sharing its liveness.
fn remove_superseded_moves(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    liveness: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) {
    forward_move_sources(
        function,
        methods,
        field_sites,
        superinstructions,
        liveness,
        scratch,
    );
    remove_dead_moves(
        function,
        methods,
        field_sites,
        superinstructions,
        liveness,
        scratch,
    );
}

/// Removes each `Move` or `LoadConst` whose destination no path reads before writing it again:
/// the copy into a temporary or a promoted local that coalescing left behind once its readers
/// moved to the source, or the `undefined` a promoted local was opened with before its first
/// real write. Both are pure and write only their result, so a dead one is unobservable. A
/// parameter's register is kept, as legacy `f.arguments` reflection reads it.
fn remove_dead_moves(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> bool {
    let Some(analysis) = removal_analysis(
        function,
        methods,
        field_sites,
        superinstructions,
        current,
        scratch,
    ) else {
        return false;
    };
    let changed = nop_unread_moves(function, &analysis);
    hand_on(
        analysis,
        &changed,
        function,
        methods,
        field_sites,
        superinstructions,
        current,
    )
}

/// Whether `i` is a pure instruction a dead move may be: removable when its result is unread.
fn removable(i: Instr) -> bool {
    i.op().traits().has(Traits::REMOVABLE_WHEN_DEAD) && !i.is_wide() && i.result_flags() == 0
}

/// The liveness a removal pass reads, or `None` when `function` has no removable instruction.
fn removal_analysis(
    function: &BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> Option<CodeLiveness> {
    if !function
        .code
        .iter()
        .any(|&instruction| removable(instruction))
    {
        return None;
    }
    CodeLiveness::of(
        current,
        function,
        methods,
        field_sites,
        superinstructions,
        scratch,
    )
}

/// The registers that hold a parameter's promoted storage, which legacy `f.arguments` reflection
/// reads; a dead move must not clobber them, and no other promoted local is observable between a
/// producer and its move.
fn parameter_register_set(function: &BcFunction) -> RegisterSet {
    function
        .local_registers
        .iter()
        .filter(|entry| entry.local < function.params)
        .fold(RegisterSet::default(), |mask, entry| {
            mask | register_bit(entry.register)
        })
}

/// Hands `analysis` on to the next pass after the instructions at `changed` were rewritten in
/// place, and whether any was.
fn hand_on(
    analysis: CodeLiveness,
    changed: &[usize],
    function: &BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
) -> bool {
    *current = Some(if changed.is_empty() {
        CodeFacts::Live(analysis)
    } else {
        analysis.rewritten(changed, function, methods, field_sites, superinstructions)
    });
    !changed.is_empty()
}

/// Drops every `Nop`, relocating jumps, handlers and source positions onto the instruction
/// that followed it. The per-pc live sets, when given, are compacted with the same map: a `Nop`
/// passes its successor's live set through, so a dropped entry loses nothing.
pub(super) fn remove_nops(
    function: &mut BcFunction,
    live: &mut Option<Vec<RegisterSet>>,
    scratch: &mut CompileScratch,
) {
    if !function
        .code
        .iter()
        .any(|instruction| instruction.op() == NOP)
    {
        return;
    }
    let old = std::mem::take(&mut function.code);
    let mut code = scratch.code_buffer(old.len());
    let map = scratch.remap(old.len());
    keep_live_instructions(&old, &mut code, map, live);
    map[old.len()] = code.len();
    if let Some(live) = live.as_mut() {
        live[code.len()] = live[old.len()];
        live.truncate(code.len() + 1);
    }
    relocate(
        &mut code,
        &mut function.wide,
        &*map,
        &mut function.handlers,
        &mut function.parameter_end_pc,
        &mut function.binding_sites,
        &mut function.source_positions,
        &old,
    );
    function.code = code;
    scratch.recycle_code(old);
}

/// The liveness of a function's code as it stands: each instruction's transfer masks and the
/// registers live before it.
struct CodeLiveness {
    transfers: Vec<(RegisterSet, RegisterSet)>,
    live: Vec<RegisterSet>,
    /// The code's successor table, which in-place `Move` and producer rewrites leave intact.
    successors: crate::bytecode::Successors,
}

/// What a pass hands the next about the code as it stands. A pass that leaves the code
/// unchanged hands on its liveness; one that rewrites instructions in place, or only drops
/// `Nop`s, hands on the transfer masks, which depend on each instruction alone and are
/// updated for the instructions it changed, so the next pass derives only the live sets.
enum CodeFacts {
    Live(CodeLiveness),
    Transfers(Vec<(RegisterSet, RegisterSet)>),
}

impl CodeFacts {
    /// Recycles the tables of the facts a pass chain ends with into `scratch`.
    fn recycle(self, scratch: &mut CompileScratch) {
        match self {
            CodeFacts::Live(analysis) => analysis.recycle(scratch),
            CodeFacts::Transfers(transfers) => scratch.recycle_transfers(transfers),
        }
    }
}

impl CodeLiveness {
    /// The liveness `current` hands on or completes, otherwise derived from the code, with its
    /// transfer and successor tables taken from `scratch`.
    fn of(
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
    fn recycle(self, scratch: &mut CompileScratch) {
        scratch.recycle_transfers(self.transfers);
        scratch.recycle_successors(self.successors);
    }

    /// Updates the facts for one span `coalesce_distant_producer_moves` coalesced. A span is a
    /// block (one entry, falling through, under handlers that read neither register) where
    /// nothing between the producer and the move touches either register, so only the live
    /// sets after the producer change:
    /// `src` is no longer read there and `dst` holds the value instead, live up to the move
    /// exactly when it is live after it. The producer's own live set is unchanged.
    fn coalesce(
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
    fn rewritten(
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
fn update_transfers(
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
fn thread_jumps(function: &mut BcFunction) {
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
fn invert_branches_over_jumps(function: &mut BcFunction) {
    let protected = protected_positions(
        &function.code,
        &function.wide,
        &function.handlers,
        function.parameter_end_pc,
        &function.binding_sites,
    );
    for pc in 0..function.code.len().saturating_sub(1) {
        let (branch, skipped) = (function.code[pc], function.code[pc + 1]);
        if branch.is_wide() || skipped.is_wide() {
            continue;
        }
        let Some(inverted) = NEGATED_JUMPS[branch.op() as usize] else {
            continue;
        };
        if protected.contains(pc + 1)
            || skipped.op() != JUMP
            || branch.jump_target() as usize != pc + 2
            || skipped.jump_target() as usize <= pc + 1
        {
            continue;
        }
        let target = skipped.jump_target();
        function.code[pc] = Instr::new(inverted, branch.register_a(), 0, 0, target);
        function.code[pc + 1] = Instr::new(NOP, 0, 0, 0, 0);
    }
}

/// The producer a `Move` at `target` of a register in `pair` coalesces with: the nearest
/// instruction before it that reads or writes either register, when everything from it to
/// the move is one basic block (no instruction after it is a jump target or handler boundary,
/// and none from it to the move leaves the block).
fn block_producer(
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
struct CoalescedSpan {
    producer: usize,
    target: usize,
    source: RegisterSet,
    destination_out: RegisterSet,
}

/// `instruction` reading register `to` wherever a register, operand or field-base field reads
/// `from`; `None` when a rewritten field does not fit the packed form.
fn substitute_register_read(instruction: Instr, from: Register, to: Register) -> Option<Instr> {
    let op = instruction.op();
    let fields = InstructionField::ALL.iter().map(|&field| {
        let value = instruction.field_value(field);
        match op.field_layout(field) {
            FieldLayout::Register if value == from => to,
            layout
                if layout.is_operand_field() && Operand(value).register_index() == Some(from) =>
            {
                Operand::register(to).0
            }
            FieldLayout::FieldBase if FieldBase(value).register_index() == Some(from) => to,
            _ => value,
        }
    });
    let [a, b, c] = <[u16; 3]>::try_from(fields.collect::<Vec<_>>()).ok()?;
    Instr::try_new(op, a, b, c, instruction.imm())
}

/// Lets a producer whose fallthrough successor returns its result return directly, including
/// when that `Return` is a jump target, the case `ReturnResult` cannot fuse; the `Return` stays
/// for its other predecessors. A `Return` on a handler or parameter-region boundary is left
/// alone: returning on its other side would cross the region. A binding site's resume PC only
/// projects the preceding call's lexical scope, so it does not block the flag. Run on every
/// function, so each producer that falls into a `Return` of its result carries the flag and
/// dispatch needs no look-ahead for terminal calls.
pub(super) fn return_through_shared_returns(function: &mut BcFunction) {
    // Only a return's producer is decoded, and the region boundaries are found once one is.
    let mut boundaries = None;
    for pc in 1..function.code.len() {
        if function.instruction_at(pc).op() != RETURN {
            continue;
        }
        // The producer is the nearest instruction before the `Return` that is not a `Nop`.
        let Some(producer_pc) = (0..pc).rev().find(|&at| function.code[at].op() != NOP) else {
            continue;
        };
        let (producer, next) = (
            function.instruction_at(producer_pc),
            function.instruction_at(pc),
        );
        if !feeds_return(producer, next) {
            continue;
        }
        let boundaries = boundaries.get_or_insert_with(|| {
            region_boundaries(
                function.code.len(),
                &function.handlers,
                function.parameter_end_pc,
                &[],
            )
        });
        if (producer_pc + 1..=pc).any(|at| boundaries.contains(at)) {
            continue;
        }
        set_returns_from_frame(function, producer_pc);
    }
}

/// Whether `producer` is a result-carrying instruction without result flags that feeds `next`, a
/// `Return` of its result register.
fn feeds_return(producer: WideInstruction, next: WideInstruction) -> bool {
    fuses(producer.op(), RETURN, |recipe| {
        matches!(recipe, Recipe::ReturnResult)
    }) && producer.result_flags() == 0
        && producer.result_register() == next.register_a()
}

/// Marks the instruction at `pc` (narrow or wide) as returning from its frame.
fn set_returns_from_frame(function: &mut BcFunction, pc: usize) {
    let packed = &mut function.code[pc];
    if packed.is_wide() {
        crate::bytecode::wide_entry_mut(&mut function.wide, *packed).set_returns_from_frame();
    } else {
        packed.set_returns_from_frame();
    }
}

/// Spells a strict function's property sets as their strict ops, so the op alone carries the
/// set's strictness and dispatch need not consult the function.
pub(super) fn express_strict_sets(function: &mut BcFunction) {
    if !function.strict {
        return;
    }
    let strict_op = |op: Op| STRICT_VARIANTS[op as usize];
    for packed in &mut function.code {
        if packed.is_wide() {
            let wide = crate::bytecode::wide_entry_mut(&mut function.wide, *packed);
            if let Some(op) = strict_op(wide.op()) {
                wide.set_op(op);
            }
        } else if let Some(op) = strict_op(packed.op()) {
            packed.set_op(op);
        }
    }
}

/// Whether `op`'s row makes one value into its result register and nothing else of its
/// registers: field A is the result, which it does not read; no other field writes a register
/// or names a window the result might fall in; it falls through or calls. Writing that value to
/// another register is then the same operation, which `ProducerMove` retargets to a `Move`'s
/// destination. A suspension (`Await`, `Yield`) writes its result on resume, from a frame the
/// tiers rebuild, so it keeps its register.
pub(super) const fn plain_producer(op: Op) -> bool {
    const fn other_field_plain(layout: FieldLayout) -> bool {
        !matches!(
            layout,
            FieldLayout::ResultRegister
                | FieldLayout::WriteRegister
                | FieldLayout::ReadWriteRegister
                | FieldLayout::OptionalRegister
                | FieldLayout::RegisterWindowBase
                | FieldLayout::RegisterCount
        )
    }
    matches!(
        op.field_layout(InstructionField::A),
        FieldLayout::ResultRegister
    ) && other_field_plain(op.field_layout(InstructionField::B))
        && other_field_plain(op.field_layout(InstructionField::C))
        && !op.result_layout().reads_result_register()
        && op.control_flow_layout().only_falls_through()
        && !op.traits().has(Traits::REGISTER_COPY)
        && !op.traits().has(Traits::SUSPENDS)
}

/// Which ops are `plain_producer`s: the rows that make one value into their result (`ProducerMove`).
const PLAIN_PRODUCERS: OpSet = row_ops!(op => plain_producer(op));

/// Whether `op`'s row makes a constant its result: the immediate is a constant-pool index, read
/// into the result register alone. `MakeConstArray` and `StringCaseIndex` also name an element
/// count, so they are not constant producers.
const fn constant_producer(op: Op) -> bool {
    matches!(op.immediate_role(), ImmediateRole::ConstantIndex)
        && matches!(
            op.field_layout(InstructionField::A),
            FieldLayout::ResultRegister
        )
        && matches!(op.field_layout(InstructionField::B), FieldLayout::Unused)
        && matches!(op.field_layout(InstructionField::C), FieldLayout::Unused)
}

/// Which ops are `constant_producer`s (`ConstantLeft` and `ConstantRight`'s first op): `LoadConst`.
const CONSTANT_PRODUCERS: OpSet = row_ops!(op => constant_producer(op));

/// Ops whose B and C fields are both `Operand` slots. A constant can fill either, and the
/// `ConstantLeft` handler rewrites C as well as B, so it needs both to be operand slots.
const CONSTANT_LEFT_SITES: OpSet = row_ops!(op =>
    matches!(op.field_layout(InstructionField::B), FieldLayout::Operand)
        && matches!(op.field_layout(InstructionField::C), FieldLayout::Operand));

/// Ops whose C field is an `Operand` slot, which `ConstantRight` rewrites.
const CONSTANT_RIGHT_SITES: OpSet =
    row_ops!(op => matches!(op.field_layout(InstructionField::C), FieldLayout::Operand));

/// Ops whose row reads a local into its result: a `ResultRegister` with a `NumericLocalTarget`
/// in B (`LoadLocal` and `LoadLocalPlain`). `LoadEnvLocal` reads an environment slot and has no
/// such B field.
pub(super) const LOCAL_READERS: OpSet = row_ops!(op =>
    matches!(op.field_layout(InstructionField::A), FieldLayout::ResultRegister)
        && matches!(op.field_layout(InstructionField::B), FieldLayout::NumericLocalTarget));

/// Ops whose B field is a `FieldBase` looked up by a `FieldLookup` immediate: the base of a field
/// read (`GetField`). `LocalField`'s second op.
const FIELD_LOOKUPS: OpSet = row_ops!(op =>
    matches!(op.field_layout(InstructionField::B), FieldLayout::FieldBase)
        && matches!(op.immediate_role(), ImmediateRole::FieldLookup));

/// Ops tagged `FRAME_LOCAL_STORE`: the first op of `StoreLoadLocal`.
const FRAME_LOCAL_STORES: OpSet = row_ops!(op => op.traits().has(Traits::FRAME_LOCAL_STORE));

/// Ops tagged `FRAME_LOCAL_LOAD`: the second op of `StoreLoadLocal`.
const FRAME_LOCAL_LOADS: OpSet = row_ops!(op => op.traits().has(Traits::FRAME_LOCAL_LOAD));

/// Ops tagged `BINARY_RESULT`: the first op of `BinaryJumpFalse`.
const BINARY_RESULTS: OpSet = row_ops!(op => op.traits().has(Traits::BINARY_RESULT));

/// Ops tagged `JUMPS_ON_FALSE`: the second op of `BinaryJumpFalse`.
const JUMPS_ON_FALSE: OpSet = row_ops!(op => op.traits().has(Traits::JUMPS_ON_FALSE));

/// Ops whose result may be written to `this` (`ResultLayout::allows_this_write`): the first op of `GetSetThis`.
const THIS_WRITE_SOURCES: OpSet = row_ops!(op => op.result_layout().allows_this_write());

/// Ops tagged `THIS_FIELD_SINK`: the second op of `GetSetThis`.
const THIS_FIELD_SINKS: OpSet = row_ops!(op => op.traits().has(Traits::THIS_FIELD_SINK));

/// Ops whose result may carry a numeric local target (`ResultLayout::allows_numeric_local`):
/// the arithmetic rows `Binary`, `NumericAdd`, `NumericMultiply`. Their store-compaction rules
/// use it as the first op.
pub(super) const NUMERIC_LOCAL_PRODUCERS: OpSet =
    row_ops!(op => op.result_layout().allows_numeric_local());

/// Ops whose B and C are both `NumericIndexOperand` slots: the element read `GetIndex`, which
/// takes two local operands as indices.
pub(super) const NUMERIC_INDEX_CONSUMERS: OpSet = row_ops!(op =>
    matches!(op.field_layout(InstructionField::B), FieldLayout::NumericIndexOperand)
        && matches!(op.field_layout(InstructionField::C), FieldLayout::NumericIndexOperand));

/// The recipes a pair's rows imply, in recipe order. Each set above states one row property the
/// recipe relies on, so the recipe holds for every op that has it.
fn rules_for(first: Op, second: Op) -> &'static [Recipe] {
    if second == RETURN {
        return return_rules(first);
    }
    if second == MOVE {
        return move_rules(first);
    }
    let (first_index, second_index) = (first as usize, second as usize);
    constant_rules(first_index, second_index)
        .or_else(|| access_rules(first_index, second_index))
        .unwrap_or(&[])
}

/// The recipes of `first` followed by a `Return`.
fn return_rules(first: Op) -> &'static [Recipe] {
    // An op whose row declares a returnable result completes its function itself when a
    // `Return` of that result follows it.
    if first.result_layout().allows_return() {
        &[Recipe::ReturnResult]
    } else {
        &[]
    }
}

/// The recipes of `first` followed by a `Move`.
fn move_rules(first: Op) -> &'static [Recipe] {
    if PLAIN_PRODUCERS.contains(first as usize) {
        &[Recipe::ProducerMove]
    } else {
        &[]
    }
}

/// The recipes of a constant producer followed by a constant's operand site.
fn constant_rules(first_index: usize, second_index: usize) -> Option<&'static [Recipe]> {
    if CONSTANT_PRODUCERS.contains(first_index) && CONSTANT_LEFT_SITES.contains(second_index) {
        Some(&[Recipe::ConstantLeft, Recipe::ConstantRight])
    } else if CONSTANT_PRODUCERS.contains(first_index)
        && CONSTANT_RIGHT_SITES.contains(second_index)
    {
        Some(&[Recipe::ConstantRight])
    } else {
        None
    }
}

/// The recipes of a register or field access pair, with the stores and branches they fuse with.
fn access_rules(first_index: usize, second_index: usize) -> Option<&'static [Recipe]> {
    if LOCAL_READERS.contains(first_index) && FIELD_LOOKUPS.contains(second_index) {
        Some(&[Recipe::LocalField])
    } else if FRAME_LOCAL_STORES.contains(first_index) && FRAME_LOCAL_LOADS.contains(second_index) {
        Some(&[Recipe::StoreLoadLocal])
    } else if BINARY_RESULTS.contains(first_index) && JUMPS_ON_FALSE.contains(second_index) {
        Some(&[Recipe::BinaryJumpFalse])
    } else if THIS_WRITE_SOURCES.contains(first_index) && THIS_FIELD_SINKS.contains(second_index) {
        Some(&[Recipe::GetSetThis])
    } else {
        None
    }
}

/// Whether a recipe of the selected kind fuses `[first, second]`.
fn fuses(first: Op, second: Op, recipe: impl Fn(Recipe) -> bool) -> bool {
    rules_for(first, second).iter().any(|&rule| recipe(rule))
}

/// Whether `op` may compute its result straight into a later `Move`'s destination when nothing
/// between them touches either register (`coalesce_distant_producer_moves`): the adjacent
/// `ProducerMove` producers, and the `DISTANT_PRODUCER` rows. Some rows are not `ProducerMove`
/// producers (`MakeObjectLiteral` and `StringConcat` take a register window, which
/// `plain_producer` excludes), and the adjacent recipe keeps its own list, since it also lets a
/// producer read its new destination. The pass refuses a producer that reads either register,
/// so no row here reads the register it writes.
fn coalesces_at_a_distance(op: Op) -> bool {
    fuses(op, MOVE, |recipe| matches!(recipe, Recipe::ProducerMove))
        || op.traits().has(Traits::DISTANT_PRODUCER)
}

struct SuperRule {
    pattern: &'static [Op],
    fuse: fn(&[Instr], &mut SiteTable<'_, Superinstruction>) -> Option<Instr>,
}

/// No superinstruction rules: a fused record would carry a second meaning for its parts, so
/// `MakeConstArray`, `Binary` and `MakeObject2` run as their own generated rows.
const SUPER_RULES: &[SuperRule] = &[];

/// The pcs of `code`'s instructions that are not `Nop`s, in order.
pub(super) fn live_positions(code: &[Instr]) -> Vec<usize> {
    (0..code.len()).filter(|&pc| code[pc].op() != NOP).collect()
}

/// The first pc after `pc` whose instruction is not a `Nop`: the instruction control reaches
/// next, since a `Nop` falls through. `None` past the end.
pub(super) fn next_live(code: &[Instr], pc: usize) -> Option<usize> {
    (pc + 1..code.len()).find(|&next| code[next].op() != NOP)
}

/// How many of `code`'s instructions are not `Nop`s: the count the code would have compacted.
pub(super) fn live_count(code: &[Instr]) -> usize {
    code.iter()
        .filter(|instruction| instruction.op() != NOP)
        .count()
}

/// `protected_positions` of `function` as it stands.
fn function_protected_positions(function: &BcFunction) -> crate::bitset::BitSet {
    protected_positions(
        &function.code,
        &function.wide,
        &function.handlers,
        function.parameter_end_pc,
        &function.binding_sites,
    )
}

pub(super) fn protected_positions(
    code: &[Instr],
    wide: &[WideInstruction],
    handlers: &[crate::bytecode::Handler],
    parameter_end_pc: u32,
    binding_sites: &[crate::bytecode::BindingSite],
) -> crate::bitset::BitSet {
    let mut protected = region_boundaries(code.len(), handlers, parameter_end_pc, binding_sites);
    for instruction in code {
        let instruction = widen(*instruction, wide);
        if instruction.op().immediate_role() == ImmediateRole::JumpTarget {
            protected.insert(instruction.jump_target() as usize);
        }
    }
    protected
}

/// Positions that open or close a handler or parameter region, or resume a binding site.
fn region_boundaries(
    length: usize,
    handlers: &[crate::bytecode::Handler],
    parameter_end_pc: u32,
    binding_sites: &[crate::bytecode::BindingSite],
) -> crate::bitset::BitSet {
    let mut protected = crate::bitset::BitSet::new(length + 1);
    for handler in handlers {
        protected.insert(handler.start as usize);
        protected.insert(handler.end as usize);
        protected.insert(handler.target as usize);
        if let Some(target) = handler.return_target {
            protected.insert(target as usize);
        }
    }
    if parameter_end_pc != 0 {
        protected.insert(parameter_end_pc as usize);
    }
    // A site's resume PC belongs to the preceding operation. Preserve this
    // boundary so fusion cannot merge that operation with its successor.
    for site in binding_sites {
        protected.insert(site.resume_pc as usize);
    }
    protected
}

fn apply_rule(
    recipe: Recipe,
    first: Instr,
    second: Instr,
    field_sites: &mut SiteTable<'_, FieldSite>,
    source_positions: &crate::bytecode::SourcePositions,
    pc: usize,
    second_pc: usize,
) -> Option<Instr> {
    let replacement = apply_recipe(recipe, first, second, field_sites)?;
    let replacement = sound_replacement(first, second, replacement)?;
    if matches!(recipe, Recipe::GetSetThis)
        && let Some(crate::bytecode::FieldLookup::Site(index)) = replacement.field_lookup()
    {
        // The source offset in effect at a pc, found by the table's own lookup rather than a
        // decoded copy of the whole table.
        let at = |pc: usize| {
            u32::try_from(pc)
                .ok()
                .and_then(|pc| source_positions.at(pc))
        };
        let site = &mut field_sites[index];
        if site.sources[0] == FieldSite::NO_SOURCE {
            site.sources[0] = FieldSite::source_word(at(pc));
        }
        site.sources[2] = FieldSite::source_word(at(second_pc));
    }
    Some(replacement)
}

fn sound_replacement(first: Instr, second: Instr, replacement: Instr) -> Option<Instr> {
    replacement
        .effect()
        .contains(first.effect().union(second.effect()))
        .then_some(replacement)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn relocate(
    code: &mut [Instr],
    wide: &mut [WideInstruction],
    map: &[usize],
    handlers: &mut [crate::bytecode::Handler],
    parameter_end_pc: &mut u32,
    binding_sites: &mut [crate::bytecode::BindingSite],
    source_positions: &mut crate::bytecode::SourcePositions,
    old_code: &[Instr],
) {
    for instruction in code.iter_mut() {
        let decoded = widen(*instruction, wide);
        if decoded.op().immediate_role() != ImmediateRole::JumpTarget {
            continue;
        }
        // A wide instruction's target lives in the wide table, which each relocation visits
        // once: packed code refers to every wide entry at most once.
        if instruction.is_wide() {
            let entry = crate::bytecode::wide_entry_mut(wide, *instruction);
            entry.set_jump_target(map[entry.jump_target() as usize] as u32);
        } else {
            let target = map[instruction.jump_target() as usize] as u32;
            assert!(instruction.try_set_jump_target(target));
        }
    }
    for handler in handlers {
        handler.start = map[handler.start as usize] as u32;
        handler.end = map[handler.end as usize] as u32;
        handler.target = map[handler.target as usize] as u32;
        if let Some(target) = handler.return_target.as_mut() {
            *target = map[*target as usize] as u32;
        }
    }
    if *parameter_end_pc != 0 {
        *parameter_end_pc = map[*parameter_end_pc as usize] as u32;
    }
    for site in binding_sites {
        site.resume_pc = map[site.resume_pc as usize] as u32;
    }
    relocate_source_positions(code.len(), source_positions, old_code, wide, map);
}

fn relocate_source_positions(
    code_len: usize,
    source_positions: &mut crate::bytecode::SourcePositions,
    old_code: &[Instr],
    wide: &[WideInstruction],
    map: &[usize],
) {
    let relocated = relocated_source_positions(code_len, source_positions, old_code, wide, map);
    *source_positions = relocated.freeze();
}

/// The table `source_positions` becomes once the code is relocated through `map`. Surviving
/// entries stream in pc order, one ahead of the cursor, so no list of them is built.
fn relocated_source_positions(
    code_len: usize,
    source_positions: &crate::bytecode::SourcePositions,
    old_code: &[Instr],
    wide: &[WideInstruction],
    map: &[usize],
) -> crate::bytecode::SourcePositionsBuilder {
    push_relocated_positions(code_len, source_positions, old_code, wide, map)
}

/// Streams the surviving entries of `source_positions` into the relocated table, in pc order.
fn push_relocated_positions(
    code_len: usize,
    source_positions: &crate::bytecode::SourcePositions,
    old_code: &[Instr],
    wide: &[WideInstruction],
    map: &[usize],
) -> crate::bytecode::SourcePositionsBuilder {
    let mut survivors = surviving_positions(source_positions, old_code, map);
    // Relocation keeps or drops entries, so the old coding bounds the new one's.
    let mut relocated =
        crate::bytecode::SourcePositionsBuilder::with_capacity(source_positions.coded_len());
    let mut origin_pc = 0;
    let mut effective = None;
    let mut previous_location = None;

    for new_pc in 0..code_len {
        origin_pc = first_origin_from(origin_pc, new_pc, old_code, map);
        // An instruction a rewrite inserted after its origin's first shares its position.
        if map.get(origin_pc) != Some(&new_pc) {
            continue;
        }
        let anchor = origin_pc;
        origin_pc += 1;
        effective = effective_entry_at(&mut survivors, anchor, effective);
        let Some(entry) = effective else {
            continue;
        };
        let location = entry.offset;
        if repeats_unobservably(previous_location, location, old_code[anchor], wide) {
            continue;
        }
        relocated.push(crate::bytecode::SourceOffset {
            pc: new_pc as u32,
            offset: location,
        });
        previous_location = Some(location);
    }
    relocated
}

/// The entries of `source_positions` whose old instruction survives the relocation.
fn surviving_positions<'p>(
    source_positions: &'p crate::bytecode::SourcePositions,
    old_code: &'p [Instr],
    map: &'p [usize],
) -> std::iter::Peekable<impl Iterator<Item = crate::bytecode::SourceOffset> + 'p> {
    source_positions
        .iter()
        .filter(move |position| source_instruction_survives(position.pc as usize, old_code, map))
        .peekable()
}

/// The last entry at or before `anchor` among the survivors, or `effective` when none is.
fn effective_entry_at(
    survivors: &mut std::iter::Peekable<impl Iterator<Item = crate::bytecode::SourceOffset>>,
    anchor: usize,
    mut effective: Option<crate::bytecode::SourceOffset>,
) -> Option<crate::bytecode::SourceOffset> {
    while survivors
        .peek()
        .is_some_and(|position| position.pc as usize <= anchor)
    {
        effective = survivors.next();
    }
    effective
}

/// The first old instruction from `origin_pc` on that survives and does not map before `new_pc`.
fn first_origin_from(
    mut origin_pc: usize,
    new_pc: usize,
    old_code: &[Instr],
    map: &[usize],
) -> usize {
    while origin_pc < old_code.len()
        && (!source_instruction_survives(origin_pc, old_code, map) || map[origin_pc] < new_pc)
    {
        origin_pc += 1;
    }
    origin_pc
}

/// Whether an entry at `location` repeats the previous kept one, so it is dropped. Call anchors
/// are observable even when their location matches a preceding Move that a later pass may remove.
fn repeats_unobservably(
    previous_location: Option<u32>,
    location: u32,
    anchor: Instr,
    wide: &[WideInstruction],
) -> bool {
    previous_location == Some(location)
        && widen(anchor, wide).op().control_flow_layout() != ControlFlowLayout::Call
}

fn source_instruction_survives(old_pc: usize, old_code: &[Instr], map: &[usize]) -> bool {
    old_code[old_pc].op() != NOP || map[old_pc] != map[old_pc + 1]
}
