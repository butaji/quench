//! The scan of a `Move`: the reads of its destination it forwards to its source, and where the
//! scan ends, from the move through its basic block.
use super::*;

/// The scan of the `Move` at `pc`, from the instruction after it through the end of its basic
/// block, or to the first redefinition of its source or destination. Each read of the
/// destination on the way is rewritten to read the source (`forward_read`). The scan stops at a
/// read that cannot be rewritten, at a protected position (a join or region boundary, where the
/// move's value may meet other values), and at an instruction that leaves the block. `dead`
/// says the destination is not read after the scan on any path the move's value reaches.
/// The most live instructions one Move's scan looks at.
const SCAN_LIMIT: usize = 64;

pub(super) fn scan_move(
    function: &BcFunction,
    analysis: &CodeLiveness,
    scope: &Scope,
    pc: usize,
    (uses, definitions): Masks<'_>,
    readers: &mut Vec<(usize, Instr)>,
) -> Option<Forwarding> {
    let mov = function.code[pc];
    if !scope.forwards(mov) {
        return None;
    }
    let (source, destination) = (mov.register_b(), mov.result_register());
    let (source_bit, destination_bit) = (register_bit(source), register_bit(destination));
    if analysis.handler_live(pc) & destination_bit != 0 {
        return None;
    }
    // Legacy `f.arguments` reflection may rewrite a parameter during the instructions between, so
    // a parameter's source forwards to its first live reader only.
    let parameter_source = source_bit & scope.parameters != 0;
    readers.clear();
    let dead = scan_reads(
        function,
        analysis,
        scope,
        pc,
        (source, destination),
        parameter_source,
        (uses, definitions),
        readers,
    );
    Some(Forwarding {
        source: source_bit,
        dead,
    })
}
/// The reads a move's scan forwards from `pc` on: the readers of the move's destination up to
/// where the scan ends, returning whether the destination is dead there (`scan_step`).
fn scan_reads(
    function: &BcFunction,
    analysis: &CodeLiveness,
    scope: &Scope,
    pc: usize,
    (source, destination): (Register, Register),
    parameter_source: bool,
    (uses, definitions): Masks<'_>,
    readers: &mut Vec<(usize, Instr)>,
) -> bool {
    let destination_bit = register_bit(destination);
    let dead_before = |at: usize| analysis.live[at] & destination_bit == 0;
    let mut live_seen = 0;
    for at in pc + 1..function.code.len() {
        if scope.protected.contains(at) {
            return dead_before(at);
        }
        if function.code[at].op() == NOP {
            continue;
        }
        if parameter_source && live_seen == 1 {
            return dead_before(at);
        }
        live_seen += 1;
        if let Some(stops_dead) = scan_live_step(
            function,
            analysis,
            live_seen,
            at,
            (source, destination),
            (uses, definitions),
            readers,
        ) {
            return stops_dead;
        }
    }
    false
}

/// The scan's step at `at`, the `live_seen`th live instruction it looks at: `Some(dead)` ends
/// the scan, `None` goes on. Past `SCAN_LIMIT` the scan ends with `dead` unset, which is
/// `Some(false)`: it bounds a long straight-line block to linear load time, and the Move stays
/// with the readers forwarded so far, which are still valid.
fn scan_live_step(
    function: &BcFunction,
    analysis: &CodeLiveness,
    live_seen: usize,
    at: usize,
    (source, destination): (Register, Register),
    (uses, definitions): Masks<'_>,
    readers: &mut Vec<(usize, Instr)>,
) -> Option<bool> {
    if live_seen > SCAN_LIMIT {
        return Some(false);
    }
    scan_step(
        function,
        analysis,
        at,
        (source, destination),
        (uses, definitions),
        readers,
    )
}

/// One instruction of a move's scan at `at`: the reader it forwards when it reads the move's
/// destination, and `Some(dead)` when the scan ends there (`dead` as `scan_move` reports it),
/// `None` when it goes on.
fn scan_step(
    function: &BcFunction,
    analysis: &CodeLiveness,
    at: usize,
    (source, destination): (Register, Register),
    (uses, definitions): Masks<'_>,
    readers: &mut Vec<(usize, Instr)>,
) -> Option<bool> {
    let instruction = function.code[at];
    let (source_bit, destination_bit) = (register_bit(source), register_bit(destination));
    let dead_after = |at: usize| {
        liveness::live_out(&analysis.successors, &analysis.live, at) & destination_bit == 0
    };
    let widened = function.widened(instruction);
    let (read, written) = (uses(widened), definitions(widened));
    if read & destination_bit != 0 {
        let Some(rewritten) = forward_read(instruction, destination, source, (uses, definitions))
        else {
            return Some(false);
        };
        readers.push((at, rewritten));
    }
    let widened_op = function.widened(instruction).op();
    if !widened_op.control_flow_layout().only_falls_through() {
        return Some(dead_after(at));
    }
    if written & destination_bit != 0 {
        return Some(true);
    }
    if written & source_bit != 0 {
        return Some(dead_after(at));
    }
    None
}
