//! Which checked operands a row finds a Number in, on every path into it: the operand of a `ToNumeric`
//! or unary `+` (`Decoded::checked`) whose number guard (`function::preludes`) is redundant.
//!
//! This runs the same kind of fact analysis as the u-jit's (`facts`), but its transfer is the b-jit's own:
//! a row continues natively where the u-jit's leaves (a string `+` takes `Variant::Concat` and writes a
//! string), so the u-jit's Number types are unsound for b-jit rows. Here a slot holds a Number only where the
//! row's stencil leaves on any other word (a numeric arithmetic row, a Number constant), or where an entry
//! guard checked the slot and no row wrote it since. Any other row writes an unknown value.
//!
//! The entry seeds are the entry guards (`link::entry::entry_rows`): a live web is a Number where its entry
//! row checks it. A resume stub (`resume::resume_stubs`) enters at its row with its own guards, so the state
//! there is the meet of the normal flow and the stub's guards. A stub the build later drops still meets,
//! which only loses facts. The state is keyed by frame slot (the web's original register), which is what the
//! guards check and what a write changes.

use quench_edge::Held;
use super::arg_facts::ArgFacts;
use super::entry_liveness::ReadFlow;
use super::repr::{Variant, variant_of};
use super::steps::Step;
use super::*;
use quench_rows::Lattice;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Analysis, Cfg, ControlEdge, Forward, fold_cfg};

/// The frame slots (original registers) that hold a Number on every path into a row.
type Held = BitSet;

/// A row's fact in the fold: `Unreached` where no path from an entry reaches it, else the slots every path into it
/// holds. Paths meet by intersection, so the fold's `join` intersects and `Unreached` is its unit.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Must {
    Unreached,
    Known(Held),
}

impl Lattice for Must {
    const TOP: Self = Self::Known(BitSet::EMPTY);
    const BOTTOM: Self = Self::Unreached;

    fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unreached, known) | (known, Self::Unreached) => known,
            (Self::Known(mut held), Self::Known(other)) => {
                held.intersect_with(&other);
                Self::Known(held)
            }
        }
    }

    fn meet(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unreached, _) | (_, Self::Unreached) => Self::Unreached,
            (Self::Known(mut held), Self::Known(other)) => {
                held.union_with(&other);
                Self::Known(held)
            }
        }
    }
}

/// The rows of a region as a fold graph: row `k` is node `k`, its edges the rows it reaches (a `Leave` is no edge).
struct RowGraph {
    edges: Vec<Vec<usize>>,
}

impl Cfg for RowGraph {
    fn count(&self) -> usize {
        self.edges.len()
    }

    fn successors(&self, row: usize, visit: &mut dyn FnMut(usize, ControlEdge)) {
        for &next in &self.edges[row] {
            visit(next, ControlEdge::Normal);
        }
    }
}

/// The forward analysis of the rows: an entry row starts with its seed, and `step` is the row's transfer on the
/// slots it holds. An unreached row stays unreached.
struct Holds<F> {
    seeds: Vec<Must>,
    step: F,
}

impl<F: Fn(usize, &Held) -> Held> Analysis<Must> for Holds<F> {
    fn transfer(&mut self, row: usize, state: &Must) -> Must {
        match state {
            Must::Unreached => Must::Unreached,
            Must::Known(held) => Must::Known((self.step)(row, held)),
        }
    }

    fn seed(&self, row: usize) -> Must {
        self.seeds.get(row).cloned().unwrap_or(Must::Unreached)
    }
}

/// The numeric kinds whose stencil leaves on any operand that is no Number. `Concat`, the one other variant
/// of `Kind::Add`, is excluded where it is selected (`variant_of`).
fn leaves_on_other(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Add
            | Kind::Sub
            | Kind::Mul
            | Kind::Div
            | Kind::And
            | Kind::Or
            | Kind::Xor
            | Kind::Shl
            | Kind::Shr
            | Kind::UShr
            | Kind::Neg
            | Kind::Rem
            | Kind::Sqrt
            | Kind::Floor
            | Kind::Ceil
            | Kind::Trunc
            | Kind::Abs
            | Kind::Round
            | Kind::Min
            | Kind::Max
            | Kind::Imul
            | Kind::Clz32
            | Kind::Fround
            | Kind::Sign
            | Kind::AddNoOverflow
            | Kind::SubNoOverflow
    )
}

/// Whether the entry at `row` checks the web `web` as a Number: the rule `entry_rows` applies to a live web.
fn checked_web(homes: &Homes, reads: &EntryReads, row: usize, web: usize) -> bool {
    match homes.place(Register::from_raw(web as u16)) {
        Place::Pin(_) | Place::PinF(_) | Place::MemInt => true,
        Place::Mem => reads.guards(row, usize::from(homes.orig[web])),
        Place::Const | Place::Imm => false,
    }
}

/// The state an entry at `row` holds: the slots of its live webs that its guards check.
fn entry_state(span: &Span, homes: &Homes, webs: &Webs, reads: &EntryReads, row: usize) -> Held {
    let mut held = Held::new(homes.orig.len().max(1));
    for web in webs.live_at(span, row as u32) {
        if checked_web(homes, reads, row, web) {
            held.insert_growing(usize::from(homes.orig[web]));
        }
    }
    held
}

/// Per row, whether the checked operand of a `checked` row is a Number on every path into it.
///
/// `reached` marks the rows control reaches, `kinds` is each row's site feedback (`variant_of`), `reads`
/// the entry guards the rows keep (`entry_reads`), and `entries` the first row of each caller PC a resume
/// stub enters at (none for a body, which only its entry enters).
pub fn proven_operands(
    span: &Span,
    decoded: &[Decoded],
    reached: &Bits,
    homes: &Homes,
    webs: &Webs,
    reads: &EntryReads,
    kinds: &[Option<OperandKinds>],
    ending: Ending,
    entries: &[(u32, u32)],
) -> BitSet {
    let state = operand_states(span, decoded, homes, webs, reads, kinds, ending, entries);
    BitSet::from_fn(decoded.len(), |k| {
        let row = &decoded[k];
        let (true, Some(Source::Register(web))) = (reached.contains(k) && row.checked, row.a)
        else {
            return false;
        };
        state[k]
            .as_ref()
            .is_some_and(|held| held.contains(usize::from(homes.orig[usize::from(web)])))
    })
}

fn operand_states(
    span: &Span,
    decoded: &[Decoded],
    homes: &Homes,
    webs: &Webs,
    reads: &EntryReads,
    kinds: &[Option<OperandKinds>],
    ending: Ending,
    entries: &[(u32, u32)],
) -> Vec<Option<Held>> {
    solve(
        span,
        decoded,
        ending,
        entries,
        |row| entry_state(span, homes, webs, reads, row),
        |k, held| {
            transfer(
                homes,
                &decoded[k],
                kinds.get(k).and_then(Option::as_ref),
                held,
            )
        },
    )
}

/// Per row, whether each operand (`a`, `b`) is an int32 on every path into it: the int32 counterpart of
/// `proven_operands`, over the same rows and entries.
///
/// Soundness: the frame slots change only through the registers a row writes (`dst`, `also`), the premise
/// `proven_operands` relies on. A slot holds an int32 only where its entry seed says so (a MemInt or int32 pinned
/// web, or a parameter the caller's key proves an int32), or where the last write to it stored an int32 word: a copy
/// or constant of an int32, a call whose callees' return fact is an int32 (`Decoded::returns`), or a row whose result
/// is always an int32 and which continues in its stencil (`yields_int32`). Every other write kills the fact, and a
/// meet keeps only the slots all paths hold.
pub fn proven_int_operands(
    span: &Span,
    decoded: &[Decoded],
    reached: &Bits,
    homes: &Homes,
    webs: &Webs,
    key: &ArgFacts,
    ending: Ending,
    entries: &[(u32, u32)],
) -> Vec<(bool, bool)> {
    let state = solve(
        span,
        decoded,
        ending,
        entries,
        |row| int_entry_state(span, homes, webs, key, row),
        |k, held| int_transfer(homes, &decoded[k], held),
    );
    let is_int = |k: usize, source: Option<Source>| match source {
        Some(Source::Register(web)) => {
            reached.contains(k)
                && state[k]
                    .as_ref()
                    .is_some_and(|held| held.contains(usize::from(homes.orig[usize::from(web)])))
        }
        _ => false,
    };
    decoded
        .iter()
        .enumerate()
        .map(|(k, row)| (is_int(k, row.a), is_int(k, row.b)))
        .collect()
}

/// The entry rows of a region: its header, and under `Ending::Region` the rows its resume stubs enter at.
fn entry_rows(span: &Span, count: usize, ending: Ending, entries: &[(u32, u32)]) -> Vec<usize> {
    let mut rows = vec![span.header as usize];
    if ending == Ending::Region {
        rows.extend(entries.iter().map(|(_, row)| *row as usize));
    }
    rows.sort_unstable();
    rows.dedup();
    rows.retain(|row| *row < count);
    rows
}

/// The state on entry to each row of a forward analysis over the rows: `seed` gives an entry row's state and `step`
/// the state after a row from the state before it. Where paths meet, the intersection keeps the slots all of them
/// hold. `None` marks a row control does not reach.
fn solve(
    span: &Span,
    decoded: &[Decoded],
    ending: Ending,
    entries: &[(u32, u32)],
    seed: impl Fn(usize) -> Held,
    step: impl Fn(usize, &Held) -> Held,
) -> Vec<Option<Held>> {
    let count = decoded.len();
    let mut seeds = vec![Must::Unreached; count];
    for row in entry_rows(span, count, ending, entries) {
        seeds[row] = Must::Known(seed(row));
    }
    let edges = decoded
        .iter()
        .enumerate()
        .map(|(k, row)| {
            row.successors(k, count, span)
                .filter_map(|next| match next {
                    Next::Row(n) => Some(n),
                    Next::Leave(_) => None,
                })
                .collect()
        })
        .collect();
    fold_cfg::<Must, Forward, _, _>(&RowGraph { edges }, &mut Holds { seeds, step })
        .into_iter()
        .map(|state| match state {
            Must::Unreached => None,
            Must::Known(held) => Some(held),
        })
        .collect()
}

/// The int32 state an entry at `row` holds: the slots of its live webs whose home is an int32 (a MemInt slot or an
/// int32 pin), which the entry holds as an int32 word, and the parameters `key` proves an int32 (argument `k` is
/// register `k`), which the caller's guarantee makes a tagged int word with no test.
fn int_entry_state(span: &Span, homes: &Homes, webs: &Webs, key: &ArgFacts, row: usize) -> Held {
    let mut held = Held::new(homes.orig.len().max(1));
    for web in webs.live_at(span, row as u32) {
        let slot = usize::from(homes.orig[web]);
        if homes.place(Register::from_raw(web as u16)).holds_int32() || key.at(slot).is_int32() {
            held.insert_growing(slot);
        }
    }
    held
}

/// Whether a numeric kind's result is an int32 on every operand the row continues on: the bitwise, shift and
/// `Math.imul`/`Math.clz32` kinds, whose results are ToInt32 values. Unsigned shift, addition, subtraction and the
/// no-overflow kinds may yield a number no int32 holds.
fn yields_int32(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::And | Kind::Or | Kind::Xor | Kind::Shl | Kind::Shr | Kind::Imul | Kind::Clz32
    )
}

/// The int32 state after `row` from `held`. A copy or constant keeps its source's int32-ness; a row `yields_int32`
/// writes an int32; anything else writes an unknown value.
fn int_transfer(homes: &Homes, row: &Decoded, held: &Held) -> Held {
    let mut out = write_state(
        homes,
        row,
        held,
        |value| value.as_int().is_some(),
        || yields_int32(row.kind),
    );
    let returns_int32 = matches!(row.step, Some(Step::Call(_))) && row.returns.is_int32();
    if let (true, Some(dst)) = (returns_int32, row.dst) {
        out.insert_growing(usize::from(homes.orig[usize::from(dst)]));
    }
    out
}

/// The state after `row` from `held`. A copy keeps its source's Number-ness; a numeric row's result is a
/// Number where the row leaves on any other operand; anything else writes an unknown value.
fn transfer(homes: &Homes, row: &Decoded, kinds: Option<&OperandKinds>, held: &Held) -> Held {
    write_state(
        homes,
        row,
        held,
        |value| value.as_number().is_some(),
        || leaves_on_other(row.kind) && variant_of(row.kind, kinds) != Variant::Concat,
    )
}

/// The state after `row` from `held`, for a fact a constant word holds where `constant` says and a computing
/// row's result holds where `computed` says. A copy keeps its source's fact; a heap or step row writes an
/// unknown value.
fn write_state(
    homes: &Homes,
    row: &Decoded,
    held: &Held,
    constant: impl Fn(Value) -> bool,
    computed: impl FnOnce() -> bool,
) -> Held {
    let slot = |web: Register| usize::from(homes.orig[usize::from(web)]);
    let source = |source: Option<Source>| match source {
        Some(Source::Register(web)) => held.contains(slot(web)),
        Some(Source::Constant(word) | Source::Value(word)) => constant(Value::from_bits(word)),
        None => false,
    };
    let value = if row.heap.is_some() || row.step.is_some() {
        false
    } else if matches!(row.kind, Kind::Move | Kind::Const) {
        source(row.a)
    } else {
        computed()
    };
    let mut out = held.clone();
    for written in [row.dst, row.also].into_iter().flatten() {
        out.remove(slot(written));
    }
    if let (true, Some(dst)) = (value, row.dst) {
        out.insert_growing(slot(dst));
    }
    out
}

/// Which entry guards of Mem slots a region keeps (`entry_rows`), by row and frame slot.
///
/// A Number guard checks the entry value of its slot. Its check is redundant where no row reads that value
/// natively before writing the slot (`entry_reads`). `kept` slots keep theirs whatever the rows read: a declared
/// Number parameter's rows rely on its guard, and an inlined frame's copies run at a leave.
pub struct EntryReads {
    /// The number-register slots (`Span::number_registers`), the only ones a Number guard checks.
    numbers: Held,
    kept: Held,
    /// Per row, the slots whose entry value a native read reaches before a write, on some path from the row.
    live: Vec<Held>,
}

impl EntryReads {
    /// Whether the entry at row `row` emits the Number guard of frame slot `slot`. A row past the analysis keeps it.
    pub fn guards(&self, row: usize, slot: usize) -> bool {
        self.numbers.contains(slot)
            && (self.kept.contains(slot)
                || self.live.get(row).is_none_or(|live| live.contains(slot)))
    }
}

/// Whether the row checks each operand it reads, so it reads no fact an entry guard provides: a bare numeric
/// row (`Decoded::number`, nothing else set) whose stencil leaves on any other operand (`leaves_on_other`), and
/// which is no `Concat` variant.
pub fn self_checking(row: &Decoded, kinds: Option<&OperandKinds>) -> bool {
    // The facts a row binds, each of which a row that a Number's own operation is `self_checking` leaves unset.
    let bound = [
        row.heap.is_some(),
        row.step.is_some(),
        row.global.is_some(),
        row.base.is_some(),
        row.also.is_some(),
        row.atom.is_some(),
        row.folded.is_some(),
        row.instanceof.is_some(),
        row.lexical.is_some(),
        row.add.is_some(),
        row.name.is_some(),
        row.ic.is_some(),
        row.declined.is_some(),
        row.holder.is_some(),
        row.cell.is_some(),
        row.class_read,
        row.proven,
        row.checked,
        row.admitted,
        row.recheck,
    ];
    let bare = !bound.contains(&true);
    bare && leaves_on_other(row.kind) && variant_of(row.kind, kinds) != Variant::Concat
}

fn predecessors(span: &Span, decoded: &[Decoded]) -> Vec<Vec<usize>> {
    let count = decoded.len();
    let mut preds = vec![Vec::new(); count];
    for (k, row) in decoded.iter().enumerate() {
        for next in row.successors(k, count, span) {
            if let Next::Row(n) = next {
                preds[n].push(k);
            }
        }
    }
    preds
}

/// The entry reads of a region's rows: a backward analysis of the slots a native read reaches before a write.
/// A self-checking row reads nothing an entry must prove; any other row reads all its registers, and a row writes
/// its destinations, which end the entry value there.
pub fn entry_reads(
    span: &Span,
    decoded: &[Decoded],
    homes: &Homes,
    kinds: &[Option<OperandKinds>],
    kept: &[Register],
) -> EntryReads {
    let capacity = homes.orig.len().max(1);
    let slot = |web: Register| usize::from(homes.orig[usize::from(web)]);
    let transfer = |block: usize, mut before: Held| {
        let row = &decoded[block];
        for written in [row.dst, row.also].into_iter().flatten() {
            before.remove(slot(written));
        }
        if !self_checking(row, kinds.get(block).and_then(Option::as_ref)) {
            for read in row.registers() {
                before.insert_growing(slot(read));
            }
        }
        before
    };
    let mut flow = ReadFlow { predecessors: predecessors(span, decoded), capacity, transfer: &transfer };
    let outs = quench_runtime::dataflow::solve_backward(&mut flow);
    let live = outs.into_iter().enumerate().map(|(row, out)| transfer(row, out.expect("seeded"))).collect();
    finish_reads(span, kept, capacity, live)
}

/// The set of the frame slots `registers` name.
fn slots(capacity: usize, registers: impl Iterator<Item = Register>) -> Held {
    let mut held = Held::new(capacity);
    for register in registers {
        held.insert_growing(usize::from(register));
    }
    held
}

fn finish_reads(span: &Span, kept: &[Register], capacity: usize, live: Vec<Held>) -> EntryReads {
    EntryReads {
        numbers: slots(capacity, span.number_registers().iter().copied()),
        kept: slots(capacity, kept.iter().copied()),
        live,
    }
}
