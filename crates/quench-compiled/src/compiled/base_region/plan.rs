use super::super::LaneHelper;
use super::call_plan::ChainRead;
use super::*;
use crate::compiled::Refusal;
use quench_bjit::numeric::supernodes::Node;
use quench_bjit::{HOLES, padded_holes};
use quench_runtime::vm::pinned::Pinned;
pub mod homes;
pub use homes::Homes;
#[path = "plan/holes.rs"]
mod holes;
pub use holes::heap_holes;
use holes::*;
#[path = "plan/chains.rs"]
mod chains;
pub use chains::{chain_reads, method_read};

/// Bind independent frame displacements whenever the row has space for both.
/// Facts occupy holes starting at 1. Only a fourth fact displaces the receiver
/// from the last hole into the upper half of the destination.
#[derive(Clone, Copy)]
struct ReadFrame {
    dst: u64,
    receiver: u64,
}

impl ReadFrame {
    fn bind<const N: usize>(self, facts: [u64; N]) -> [u64; HOLES] {
        const { assert!(N < HOLES) };
        let mut holes = [0; HOLES];
        if N == HOLES - 1 {
            holes[0] = site_object_hole(self.dst, self.receiver);
        } else {
            holes[0] = self.dst;
            holes[HOLES - 1] = self.receiver;
        }
        holes[1..1 + N].copy_from_slice(&facts);
        holes
    }
}

/// A full row shares one hole between the two frame offsets.
fn site_object_hole(destination: u64, receiver: u64) -> u64 {
    destination | receiver << numeric::site_bits::SITE_OBJECT_AT
}

/// The place and hole of an operand: an int32 constant is an immediate.
pub fn operand(homes: &Homes, source: Option<Source>) -> (Place, u64) {
    match source {
        Some(Source::Register(register)) => (
            homes.place(register),
            homes.offset(register),
        ),
        Some(Source::Constant(word)) if word >> HALF == INT_HIGH => {
            (Place::Imm, word & u64::from(u32::MAX))
        }
        Some(Source::Constant(word) | Source::Value(word)) => (Place::Const, word),
        None => (Place::Mem, 0),
    }
}

/// Where an exit hole of a row, or a leave row, goes: the one exit kind of the b-jit. A body row's exit
/// lies in the cold area after the hot rows, so a row falls through to its successor; a leave row is
/// one of the cold rows (`link::exits::Leaves`), named by the same kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoleKind {
    /// Leaves at `pc` with the live pinned registers written back first. A body row's guard that
    /// failed before its effects enters a stub that writes them back, unless `pc` is inlined.
    Pc(u32),
    /// Leaves at `pc`; nothing is written back (the chain's spills already ran).
    At(u32),
    /// Leaves with the entry word of a failed entry; nothing is written back.
    Entry,
    /// `LEAVE_STATUS`: the (status, word) the row left with.
    Status,
    /// Completes the activation at `pc` with the register slot at byte offset `slot`, the live pinned
    /// registers written back first (a body's `Return`).
    Return { pc: u32, slot: u64 },
    /// The part this many parts after the row's own in its run: a fast arm's miss into the helper
    /// step laid out behind it, where nothing has been written back or changed.
    Ahead(usize),
}

/// A row that leaves the function at `pc`, or completes the activation with the register slot
/// at byte offset `returns`.
#[derive(Clone, Copy)]
pub struct Stop {
    pub pc: u32,
    pub returns: Option<u64>,
}

/// Where a row branches to: a bytecode PC (a row of the region, or a leave outside it), or a part
/// of the run of rows its own instruction makes (`Planned::pre`, itself, `post`, in order), where
/// the run's length is the row that follows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    Pc(u32),
    Part(usize),
}

/// A row placed in the program: its stencil, hole values and branch target.
pub struct Planned {
    pub stencil: &'static Stencil,
    /// The row's library code, which a tile of this row and its neighbour is looked up by (`tile`);
    /// none for a tile itself and for the rows no supernode names (chains, leaves).
    pub node: Option<Node>,
    pub holes: [u64; HOLES],
    pub branch: Option<Branch>,
    /// The exits of the row by exit kind.
    pub exits: Vec<HoleKind>,
    /// Rows that run before and after this one at the same PC (a heap row reads and writes tagged
    /// frame slots only; these move its operands and result between the slot and a pinned register).
    pub pre: Vec<Planned>,
    pub post: Vec<Planned>,
    /// Set for a row that leaves the function or completes it: it jumps to its leave row.
    pub stop: Option<Stop>,
    /// The call record the row reads (`CallRecord`), which the code must not outlive.
    pub owned: Vec<Pinned<quench_facts::call_record::CallRecord>>,
    /// Reached only through a fast row's miss (`steps::behind`): laid out after the hot rows.
    pub cold: bool,
    /// The holes that name a symbol the loader resolves, each with its symbol (`CallPart::symbols`).
    pub symbolic: Symbolic,
}

/// The most holes of one row that name symbols: the generic row's semantic entry and operand record.
pub const SYMBOLIC_HOLES: usize = 2;

/// The holes of a row whose run-time address is a symbol the loader resolves, each with its symbol.
pub type Symbolic = [Option<(u8, crate::aot_image::Symbol)>; SYMBOLIC_HOLES];

/// A row that names no symbol.
pub const NO_SYMBOLS: Symbolic = [None; SYMBOLIC_HOLES];

impl Planned {
    /// The run with the rows `before` laid out ahead of it at the same PC: the parts the run names by
    /// index (`Branch::Part`) are `before.len()` parts later.
    pub fn after(mut self, before: Vec<Planned>) -> Self {
        let shift = before.len();
        let later = |part: &mut Planned| {
            if let Some(Branch::Part(index)) = &mut part.branch {
                *index += shift;
            }
        };
        self.pre.iter_mut().for_each(later);
        later(&mut self);
        self.post.iter_mut().for_each(later);
        self.pre.splice(0..0, before);
        self
    }

    pub fn single(
        stencil: &'static Stencil,
        holes: [u64; HOLES],
        target: Option<u32>,
        exit_pc: Option<u32>,
    ) -> Self {
        Self {
            stencil,
            node: None,
            holes,
            branch: target.map(Branch::Pc),
            exits: exit_pc.map(HoleKind::Pc).into_iter().collect(),
            pre: Vec::new(),
            post: Vec::new(),
            stop: None,
            owned: Vec::new(),
            cold: false,
            symbolic: NO_SYMBOLS,
        }
    }
}

/// The plan of a heap row, given its (place, hole) of destination, first and second operand; a row
/// that defines a second register (a name call's receiver) has its definition run after it.
fn heap_plan(
    decoded: &Decoded,
    homes: &Homes,
    heap: Heap,
    pc: u32,
    [(dst, dst_hole), (a, a_hole), (b, b_hole)]: [(Place, u64); 3],
) -> Result<Planned, Refusal> {
    let stores = matches!(heap, Heap::GlobalStore | Heap::SiteStore | Heap::ThisStore);
    let entry = heap_entry(decoded, heap, a, stores);
    // A store row's `entry` is its gate (`Decoded::gated`), not the entry variant whose base hole is the site's entry
    // offset: its base hole stays the object register's frame offset, which a gated `SiteStore` read as the site's
    // entry offset before, so its receiver was a frame word that is no object and every gated store left.
    let holes = heap_holes(
        decoded,
        homes,
        heap,
        entry && !stores,
        [dst_hole, a_hole, b_hole],
    );
    // The row's stencil reads pinned operands and delivers a pinned result itself.
    let row = heap_row_of(heap, (dst, a, b), entry);
    let frame = ReadFrame { dst: dst_hole, receiver: a_hole };
    if let Some(run) = read_arms::read_run(decoded, row, pc, frame)? {
        return Ok(run);
    }
    let planned = planned_heap_row(decoded, homes, row, holes, pc)?;
    if let (Heap::Identity, Some(target)) = (heap, decoded.target) {
        return missing_to(planned, pc, target);
    }
    ic_plan(
        decoded,
        homes,
        heap,
        pc,
        [(dst, dst_hole), (a, a_hole)],
        planned,
    )
}

/// The guard `guard` at `pc` whose miss branches to the row `target` (the next callee of a call's dispatch,
/// `stitch::What::Ahead`) instead of leaving: its hit takes the jump to the next row, which the stitcher drops where that
/// row follows, and its miss the jump to `target`, laid out with the cold parts.
fn missing_to(guard: Planned, pc: u32, target: u32) -> Result<Planned, Refusal> {
    let mut miss = steps::branches::jump_to(target)?;
    miss.cold = true;
    Ok(Planned {
        exits: vec![HoleKind::Ahead(2)],
        post: vec![steps::branches::jump_to(pc + 1)?, miss],
        ..guard
    })
}

/// The heap row of `heap` over its destination, first and second operand places, in its entry variant or not.
fn heap_row_of(heap: Heap, (dst, a, b): (Place, Place, Place), entry: bool) -> HeapRow {
    HeapRow {
        heap,
        dst,
        a,
        b,
        entry,
    }
}

/// Whether a heap row is the entry variant: a store's gate, else the variant its heap and hole name.
fn heap_entry(decoded: &Decoded, heap: Heap, a: Place, stores: bool) -> bool {
    if stores {
        decoded.gated(a)
    } else {
        heap_variant(heap, decoded.hole)
    }
}

/// The planned heap row `row` over its holes, with the row that carries its `also` receiver after it.
fn planned_heap_row(
    decoded: &Decoded,
    homes: &Homes,
    row: HeapRow,
    holes: [u64; HOLES],
    pc: u32,
) -> Result<Planned, Refusal> {
    let mut planned = Planned {
        node: Some(Node::Heap(row.code())),
        ..Planned::single(
            base_rows::stencil(row)?,
            holes,
            row.heap.continues_at_taken().then_some(pc + 1),
            Some(pc),
        )
    };
    for receiver in decoded.also.into_iter().flatten() {
        planned.post.push(receiver_row(homes, receiver, pc)?);
    }
    Ok(planned)
}

/// The row that leaves at the next instruction unless the object register at frame offset `receiver` is
/// a direct object (`Heap::IcProof`).
fn proof_row(receiver: u64, pc: u32) -> Result<Planned, Refusal> {
    let row = HeapRow {
        heap: Heap::IcProof,
        dst: Place::Mem,
        a: Place::Mem,
        b: Place::Mem,
        entry: false,
    };
    Ok(Planned::single(
        base_rows::stencil(row)?,
        padded_holes([receiver]),
        None,
        Some(pc + 1),
    ))
}

/// Whether a row of `variant` speculates int32 operands, given whether the representations make
/// it `general`: the double variant never does, the others as the representations say. A
/// `Variant::Concat` site would call the runtime (`body_string_concat`) through the helper row
/// (`call_plan`), whose payload only a region that crosses with the activation's dispatch has;
/// until then it takes the generic row, whose tag guard exits at the PC for a string operand and
/// writes nothing.
fn speculates(variant: Variant, general: bool) -> bool {
    variant != Variant::Double && !general
}

/// The row of the variant's speculation or, where the library holds none, of the speculation the
/// representations give, with its stencil.
fn chosen_row(
    kind: Kind,
    [dst, a, b]: [Place; 3],
    variant: Variant,
    general: bool,
) -> Result<(numeric::Row, &'static Stencil), Refusal> {
    let row = |speculate| {
        let row = numeric::Row {
            kind,
            dst,
            a,
            b,
            speculate,
        };
        numeric::stencil(row).map(|stencil| (row, stencil))
    };
    // A no-overflow row the library holds no places for (a double operand's register) is the checked row, which
    // takes the same int32 operands and tests the overflow the proof did not need.
    let checked = |speculate| {
        let row = numeric::Row {
            kind: super::exact::checked(kind),
            dst,
            a,
            b,
            speculate,
        };
        numeric::stencil(row).map(|stencil| (row, stencil))
    };
    row(speculates(variant, general))
        .or_else(|_| row(!general))
        .or_else(|_| checked(speculates(variant, general)))
        .map_err(|_| Refusal::Unlowered(None))
}

/// The row of `decoded` at `pc`, which takes general semantics where `general` and the speculation of
/// its feedback `variant`; a backward jump takes the poll row the layout's ending names.
pub fn plan(
    decoded: &Decoded,
    layout: &Layout,
    pc: u32,
    (general, variant): (bool, Variant),
    helpers: LaneHelpers,
) -> Result<Planned, Refusal> {
    planned_row(decoded, layout, pc, (general, variant), helpers)
}

/// `plan` before an image body's misses are taken to the step helper.
fn planned_row(
    decoded: &Decoded,
    layout: &Layout,
    pc: u32,
    (general, variant): (bool, Variant),
    helpers: LaneHelpers,
) -> Result<Planned, Refusal> {
    if decoded.step.is_some() {
        return plan_step(decoded, layout, pc, helpers);
    }
    let homes = &layout.homes;
    let (a, a_hole) = operand(homes, decoded.a);
    let (b, b_hole) = operand(homes, decoded.b);
    let (dst, dst_hole) = operand(homes, decoded.dst.map(Source::Register));
    let ((a, a_hole), (b, b_hole)) = double_operands(decoded, dst, (a, a_hole), (b, b_hole));
    let operands = [(dst, dst_hole), (a, a_hole), (b, b_hole)];
    if let Some(heap) = decoded.heap {
        return heap_row(decoded, layout, pc, helpers, heap, operands);
    }
    if let Some(planned) =
        proven_int_row(decoded, layout, pc, (general, variant, helpers), operands)
    {
        return Ok(planned);
    }
    number_plan(
        decoded,
        layout,
        pc,
        (general, variant, helpers),
        [(dst, dst_hole), (a, a_hole), (b, b_hole)],
    )
}

/// The operands of a number row. A double row reads an int32 constant as the double it converts to: a constant word, which no
/// code folds. Applies where a register operand is a pinned double, or the row's kind computes in f64 only, and the row is
/// no heap row.
fn double_operands(
    decoded: &Decoded,
    dst: Place,
    (a, a_hole): (Place, u64),
    (b, b_hole): (Place, u64),
) -> ((Place, u64), (Place, u64)) {
    let double = |place, hole: u64| {
        if place == Place::Imm {
            (Place::Const, f64::from(hole as u32 as i32).to_bits())
        } else {
            (place, hole)
        }
    };
    let floats = ([dst, a, b]
        .iter()
        .any(|place| matches!(place, Place::PinF(_)))
        || decoded.kind.is_float_only())
        && decoded.heap.is_none();
    if floats {
        (double(a, a_hole), double(b, b_hole))
    } else {
        ((a, a_hole), (b, b_hole))
    }
}

/// A frame slot the int32 proof holds (`proven`) reads as the int32 its low bits hold, with no tag test: its `MemInt` place.
fn proven_int_place(place: Place, proven: bool) -> Place {
    if place == Place::Mem && proven {
        Place::MemInt
    } else {
        place
    }
}

/// The row of a heap instruction: the VM's own step where the stored operand's type its slot does not admit, else the heap
/// row's plan, with the store guard behind it where the proofs re-admit the store (`Decoded::recheck`).
fn heap_row(
    decoded: &Decoded,
    layout: &Layout,
    pc: u32,
    helpers: LaneHelpers,
    heap: Heap,
    [(dst, dst_hole), (a, a_hole), (b, b_hole)]: [(Place, u64); 3],
) -> Result<Planned, Refusal> {
    // A store whose operand's type its slot's observation does not admit is the VM's own.
    if let Some(step) = decoded.declines(a) {
        return plan_step(&Decoded::step(step, None), layout, pc, helpers);
    }
    let planned = heap_plan(
        decoded,
        &layout.homes,
        heap,
        pc,
        [(dst, dst_hole), (a, a_hole), (b, b_hole)],
    )?;
    Ok(if decoded.recheck {
        planned.after(vec![stores_guard(pc)?])
    } else {
        planned
    })
}

/// The run's stores test before a store the proofs re-admit (`Decoded::recheck`), a mid-body guard: a miss leaves at the
/// store's PC with nothing written, as a failed store guard does (`HoleKind::Pc`), and a hit falls into the store.
fn stores_guard(pc: u32) -> Result<Planned, Refusal> {
    let row = HeapRow {
        heap: Heap::Stores,
        dst: Place::Mem,
        a: Place::Mem,
        b: Place::Mem,
        entry: false,
    };
    Ok(Planned::single(
        base_rows::stencil(row)?,
        padded_holes([0, 0, 0]),
        None,
        Some(pc),
    ))
}

#[path = "plan/fallback.rs"]
mod fallback;
#[path = "plan/numbers.rs"]
mod numbers;
pub(in crate::compiled::base_region) use numbers::poll_holes;
use self::fallback::*;
#[path = "plan/read_arms.rs"]
mod read_arms;
use self::numbers::*;
#[path = "plan/ic.rs"]
mod ic;
use self::ic::*;

#[path = "plan/int_rows.rs"]
mod int_rows;
use int_rows::*;

/// Whether `place` holds a number the row reads or writes in a register or as an int32 in memory, not a tagged word.
pub fn holds_number(place: Place) -> bool {
    matches!(place, Place::Pin(_) | Place::PinF(_) | Place::MemInt)
}

/// A leave row: the stub that tags the pinned registers back and returns `word`.
pub fn leave_row(code: Vec<u8>) -> Stencil {
    Stencil {
        hot_len: code.len(),
        code: code.into(),
        relocs: Vec::new(),
        imm32: Vec::new(),
        tail: None,
    }
}
