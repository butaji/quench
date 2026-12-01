//! Copy propagation over the bytecode: a read of a `Move`'s destination takes its source.
use super::*;
use crate::bytecode::WideInstruction;
use crate::compile::CompileScratch;
use reads::forward_read;

mod reads;
mod scan;

use scan::scan_move;

#[cfg(test)]
#[path = "copies_tests.rs"]
mod tests;

/// Lets the reads of a `Move`'s destination read the move's source instead, through the rest of
/// the move's basic block: `d = Move s; …; x(d)` becomes `Nop; …; x(s)`. Control reaches each
/// reader only through the move, by instructions that fall through without writing `s` or `d`
/// (`scan_move`), so `s` still holds the value there. When no path reads `d` after the scan, the
/// move is dead and becomes a `Nop` too. A parameter's register is never a destination (legacy
/// `f.arguments` reflection reads it). Inside a handler region the move's reads are rewritten
/// only when no covering handler reads `d` (`CodeLiveness::handler_live`): an abrupt completion
/// in the span enters that handler with `s` and `d` as the span left them, so only `d` can
/// differ. Only register, operand and field-base fields are rewritten; a read through a window
/// or a register pair is never rewritten (`forward_read`). A read of a binding a statement
/// copied before evaluating its other operands (`o.v = o.v + 1`) then reads the binding: each
/// tier sees one value, not a copy.
pub(super) fn forward_move_sources(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> bool {
    let Some(analysis) = move_analysis(
        function,
        methods,
        field_sites,
        superinstructions,
        current,
        scratch,
    ) else {
        return false;
    };
    forward_analysed_moves(
        analysis,
        function,
        methods,
        field_sites,
        superinstructions,
        current,
        scratch,
    )
}

/// Forwards the moves of `function` over its code `analysis`, then hands the changed positions on
/// to the code liveness the rest of the pass uses; reports whether a rewrite happened.
fn forward_analysed_moves(
    mut analysis: CodeLiveness,
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> bool {
    let changed = forward_scanned_moves(
        function,
        &mut analysis,
        methods,
        field_sites,
        superinstructions,
        scratch,
    );
    finish_forwarded_moves(
        analysis,
        changed,
        function,
        methods,
        field_sites,
        superinstructions,
        current,
        scratch,
    )
}

/// Hands the forwarded positions on to the code liveness the rest of the pass uses, sorted and
/// without repeats; the position buffer goes back to `scratch`.
fn finish_forwarded_moves(
    analysis: CodeLiveness,
    mut changed: Vec<usize>,
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> bool {
    changed.sort_unstable();
    changed.dedup();
    let rewrote = hand_on(
        analysis,
        &changed,
        function,
        methods,
        field_sites,
        superinstructions,
        current,
    );
    scratch.changed = changed;
    rewrote
}

/// Forwards each move of `function` that `scan_move` finds a forwarding for, returning the
/// positions it changed, unsorted; the scratch's readers are given back to `scratch`.
fn forward_scanned_moves(
    function: &mut BcFunction,
    analysis: &mut CodeLiveness,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    scratch: &mut CompileScratch,
) -> Vec<usize> {
    let scope = Scope::of(function);
    // The changed pcs, the readers of one move, and the readers already forwarded, all taken
    // from `scratch` and given back below.
    let mut changed = std::mem::take(&mut scratch.changed);
    let mut readers = std::mem::take(&mut scratch.readers);
    let mut rewritten_readers = std::mem::take(&mut scratch.rewritten_readers);
    changed.clear();
    rewritten_readers.reset(function.code.len());
    forward_each_move(
        function,
        analysis,
        &scope,
        methods,
        field_sites,
        superinstructions,
        &mut readers,
        &mut rewritten_readers,
        &mut changed,
    );
    scratch.readers = readers;
    scratch.rewritten_readers = rewritten_readers;
    changed
}

/// The liveness of `function`'s code when it has a move to forward, else `None`.
fn move_analysis(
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
        .any(|instruction| instruction.op() == MOVE)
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

/// Forwards the reads of each move of `function` in code order, `scan_move` finding each one's
/// readers, which are rewritten as `apply_forwarding` does.
fn forward_each_move(
    function: &mut BcFunction,
    analysis: &mut CodeLiveness,
    scope: &Scope,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    readers: &mut Vec<(usize, Instr)>,
    rewritten_readers: &mut crate::bitset::BitSet,
    changed: &mut Vec<usize>,
) {
    for pc in 0..function.code.len() {
        if rewritten_readers.contains(pc) {
            continue;
        }
        forward_at(
            function,
            analysis,
            scope,
            pc,
            (methods, field_sites, superinstructions),
            readers,
            rewritten_readers,
            changed,
        );
    }
}

/// Forwards the move at `pc`, if `scan_move` finds a forwarding for it: its readers are
/// rewritten and the positions changed recorded, as `apply_forwarding` does.
fn forward_at(
    function: &mut BcFunction,
    analysis: &mut CodeLiveness,
    scope: &Scope,
    pc: usize,
    (methods, field_sites, superinstructions): (
        &(impl liveness::MethodArguments + ?Sized),
        &[FieldSite],
        &[Superinstruction],
    ),
    readers: &mut Vec<(usize, Instr)>,
    rewritten_readers: &mut crate::bitset::BitSet,
    changed: &mut Vec<usize>,
) {
    let Some(forwarding) = scan_forwarding_at(
        function,
        analysis,
        scope,
        pc,
        (methods, field_sites, superinstructions),
        readers,
    ) else {
        return;
    };
    apply_forwarding(
        function,
        analysis,
        pc,
        &forwarding,
        readers,
        rewritten_readers,
        changed,
    );
}

/// The forwarding `scan_move` finds for the move at `pc`, with the uses and definitions of its
/// instructions as `liveness` reads them.
fn scan_forwarding_at(
    function: &BcFunction,
    analysis: &CodeLiveness,
    scope: &Scope,
    pc: usize,
    (methods, field_sites, superinstructions): (
        &(impl liveness::MethodArguments + ?Sized),
        &[FieldSite],
        &[Superinstruction],
    ),
    readers: &mut Vec<(usize, Instr)>,
) -> Option<Forwarding> {
    let uses = |instruction: WideInstruction| {
        liveness::uses(instruction, methods, field_sites, superinstructions)
    };
    let definitions =
        |instruction: WideInstruction| liveness::definitions(instruction, superinstructions);
    scan_move(
        function,
        analysis,
        scope,
        pc,
        (&uses, &definitions),
        readers,
    )
}

/// Rewrites the readers one scan forwarded, extends the source's liveness over the span they
/// cover, and drops the move itself when it is dead and forwarded something.
fn apply_forwarding(
    function: &mut BcFunction,
    analysis: &mut CodeLiveness,
    pc: usize,
    forwarding: &Forwarding,
    readers: &[(usize, Instr)],
    rewritten_readers: &mut crate::bitset::BitSet,
    changed: &mut Vec<usize>,
) {
    for &(at, rewritten) in readers {
        function.code[at] = rewritten;
        rewritten_readers.insert(at);
        changed.push(at);
    }
    // Why the live sets this scan leaves stale are safe for the next scans. Each rewritten
    // reader now reads the source where it read the destination, so the source is live from
    // the move through the last reader: the loop adds it over that range, the only bit a
    // rewrite could leave under-approximated. The destination is only over-approximated
    // there, since no reader reads it any more and keeping it live is conservative. Nothing
    // before the move changes: the move read the source and wrote the destination itself.
    // Each later scan takes its masks from the code as it now stands (`liveness::uses` and
    // `definitions` of each instruction), so a rewritten reader or a dropped move is seen at
    // once, and `hand_on` re-derives the transfer masks of the changed positions.
    if let Some(&(last, _)) = readers.last() {
        for live in &mut analysis.live[pc + 1..=last] {
            *live |= forwarding.source;
        }
    }
    if forwarding.dead && !readers.is_empty() {
        function.code[pc] = Instr::new(NOP, 0, 0, 0, 0);
        changed.push(pc);
    }
}

/// What copy propagation may not cross or rewrite in a function.
struct Scope {
    protected: crate::bitset::BitSet,
    /// The parameters' promoted storage.
    parameters: RegisterSet,
}

impl Scope {
    fn of(function: &BcFunction) -> Self {
        let parameters = function
            .local_registers
            .iter()
            .filter(|entry| entry.local < function.params)
            .fold(RegisterSet::default(), |mask, entry| {
                mask | register_bit(entry.register)
            });
        Self {
            protected: protected_positions(
                &function.code,
                &function.wide,
                &function.handlers,
                function.parameter_end_pc,
                &function.binding_sites,
            ),
            parameters,
        }
    }

    /// Whether the instruction is a plain `Move` of one register to another that is no
    /// parameter's storage. A promoted local's register may take it: the move's destination is
    /// dead after its one reader, so the write is unobservable, as `remove_dead_moves` drops
    /// such a write; this is the per-iteration copy of `for (let i ...)` that its body reads
    /// (`a + i` then reads the loop's `i`). Only a parameter's register is reflected
    /// (`f.arguments`).
    fn forwards(&self, mov: Instr) -> bool {
        mov.op() == MOVE
            && !mov.is_wide()
            && register_bit(mov.result_register()) & self.parameters == 0
            && mov.register_b() != mov.result_register()
    }
}

impl CodeLiveness {
    /// The registers the handlers covering `pc` read on entry: their targets' live sets.
    ///
    /// A rewrite may change which of two registers holds a value inside a span when no handler
    /// can observe either: an abrupt completion inside the span enters these handlers with every
    /// register as the span left it. A span never crosses a protected position, which includes
    /// each handler's start, end and target, so every instruction of a span is covered by the
    /// same handlers as its first one, and this set answers for all of them.
    pub(super) fn handler_live(&self, pc: usize) -> RegisterSet {
        self.successors
            .at(pc)
            .filter(|&(_, edge)| edge == crate::bytecode::ControlEdge::Handler)
            .fold(RegisterSet::default(), |live, (target, _)| {
                live | self.live.get(target).copied().unwrap_or_default()
            })
    }
}

/// The read and write masks of an instruction, taken of its widened form: a packed wide
/// instruction is only a reference into the function's wide table (`BcFunction::widened`).
type Masks<'m> = (
    &'m dyn Fn(WideInstruction) -> RegisterSet,
    &'m dyn Fn(WideInstruction) -> RegisterSet,
);

/// What forwarding one `Move` does: its source, and whether its destination is dead once the
/// scan ends. The readers its value reaches, each rewritten to read the source, are in the
/// scan's `readers`.
struct Forwarding {
    source: RegisterSet,
    dead: bool,
}
