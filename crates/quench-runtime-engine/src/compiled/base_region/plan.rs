use super::super::LaneHelper;
use super::call_plan::ChainRead;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_bjit::numeric::supernodes::Node;
use quench_bjit::{HOLES, padded_holes};
pub(crate) mod homes;
pub(crate) use homes::Homes;

/// The place and hole of an operand: an int32 constant is an immediate.
pub(crate) fn operand(homes: &Homes, source: Option<Source>) -> (Place, u64) {
    match source {
        Some(Source::Register(register)) => (
            homes.place(register),
            u64::from(homes.orig[usize::from(register)]) * SLOT,
        ),
        Some(Source::Constant(word)) if word >> HALF == INT_HIGH => {
            (Place::Imm, word & u64::from(u32::MAX))
        }
        Some(Source::Constant(word) | Source::Value(word)) => (Place::Const, word),
        None => (Place::Mem, 0),
    }
}

/// Where an exit hole of a row, by exit kind, is patched to. Every exit lies in the cold area
/// after the hot rows, so a row falls through to its successor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Exit {
    /// A stub that names `pc` and enters the routine writing the live pinned registers back, then
    /// leaves at `pc`: a guard that failed before the row's effects.
    Spilling(u32),
    /// Leave at this pc; nothing is written back (the chain's spills already ran).
    At(u32),
    /// `LEAVE_STATUS`: the (status, word) the row left with.
    Status,
    /// The part this many parts after the row's own in its run: a fast arm's miss into the helper
    /// step laid out behind it, where nothing has been written back or changed.
    Ahead(usize),
}

/// A row that leaves the function at `pc`, or completes the activation with the register slot
/// at byte offset `returns`.
#[derive(Clone, Copy)]
pub(crate) struct Stop {
    pub(crate) pc: u32,
    pub(crate) returns: Option<u64>,
}

/// Where a row branches to: a bytecode PC (a row of the region, or a leave outside it), or a part
/// of the run of rows its own instruction makes (`Planned::pre`, itself, `post`, in order), where
/// the run's length is the row that follows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Branch {
    Pc(u32),
    Part(usize),
}

/// A row placed in the program: its stencil, hole values and branch target.
pub(crate) struct Planned {
    pub(crate) stencil: &'static Stencil,
    /// The row's library code, which a tile of this row and its neighbour is looked up by (`tile`);
    /// none for a tile itself and for the rows no supernode names (chains, leaves).
    pub(crate) node: Option<Node>,
    pub(crate) holes: [u64; HOLES],
    pub(crate) branch: Option<Branch>,
    /// The exits of the row by exit kind.
    pub(crate) exits: Vec<Exit>,
    /// Rows that run before and after this one at the same PC (a heap row reads and writes tagged
    /// frame slots only; these move its operands and result between the slot and a pinned register).
    pub(crate) pre: Vec<Planned>,
    pub(crate) post: Vec<Planned>,
    /// Set for a row that leaves the function or completes it: it jumps to its leave row.
    pub(crate) stop: Option<Stop>,
    /// The call record the row reads (`CallRecord`), which the code must not outlive.
    pub(crate) owned: Vec<Box<quench_bjit::call_record::CallRecord>>,
    /// Reached only through a fast row's miss (`steps::behind`): laid out after the hot rows.
    pub(crate) cold: bool,
    /// The holes that name a symbol the loader resolves, each with its symbol (`CallPart::symbols`).
    pub(crate) symbolic: Symbolic,
}

/// The most holes of one row that name symbols: the generic row's semantic entry and operand record.
pub(crate) const SYMBOLIC_HOLES: usize = 2;

/// The holes of a row whose run-time address is a symbol the loader resolves, each with its symbol.
pub(crate) type Symbolic = [Option<(u8, crate::aot_image::Symbol)>; SYMBOLIC_HOLES];

/// A row that names no symbol.
pub(crate) const NO_SYMBOLS: Symbolic = [None; SYMBOLIC_HOLES];

impl Planned {
    /// The run with the rows `before` laid out ahead of it at the same PC: the parts the run names by
    /// index (`Branch::Part`) are `before.len()` parts later.
    pub(crate) fn after(mut self, before: Vec<Planned>) -> Self {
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

    /// The run with `next`'s parts laid out after its own at the same PC: `next`'s own parts (`Branch::Part`) shift past them.
    pub(crate) fn then_run(&mut self, mut next: Planned) {
        let shift = self.pre.len() + 1 + self.post.len();
        let (pre, post) = (
            std::mem::take(&mut next.pre),
            std::mem::take(&mut next.post),
        );
        self.owned.append(&mut next.owned);
        self.post.extend(
            pre.into_iter()
                .chain(std::iter::once(next))
                .chain(post)
                .map(|mut part| {
                    if let Some(Branch::Part(index)) = &mut part.branch {
                        *index += shift;
                    }
                    part
                }),
        );
    }

    pub(crate) fn single(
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
            exits: exit_pc.map(Exit::Spilling).into_iter().collect(),
            pre: Vec::new(),
            post: Vec::new(),
            stop: None,
            owned: Vec::new(),
            cold: false,
            symbolic: NO_SYMBOLS,
        }
    }
}

/// Whether a heap row is the variant its decode's `hole` selects: an array the entry record holds
/// is named by its record offset, else by its slot; a site read is a chain of two reads, a
/// folded read of the receiver stands on the receiver. A store's variant is its gate (`Decoded::gated`).
fn heap_variant(heap: Heap, hole: u64) -> bool {
    match heap {
        Heap::Store | Heap::Index | Heap::TypedStore(_) | Heap::TypedIndex(_) => hole != 0,
        Heap::TypedLength => true,
        Heap::SiteChain | Heap::ThisChain | Heap::ThisHeld => true,
        _ => false,
    }
}

/// The hole values of the rows that read or store through a field cache entry, read a folded
/// prototype-held field, or take the receiver: `None` for any other row. `base` is the frame offset of
/// the object register a store writes through.
fn site_holes(
    decoded: &Decoded,
    heap: Heap,
    base: u64,
    [dst_hole, a_hole, _]: [u64; 3],
) -> Option<[u64; HOLES]> {
    let upper = quench_runtime::value::NarrowLayout::upper_words() as u64;
    let folded = decoded.folded.map_or(0, Folded::word);
    let object = dst_hole | a_hole << numeric::site_bits::SITE_OBJECT_AT;
    Some(padded_holes(match heap {
        Heap::SiteStore => [base, a_hole, decoded.hole, decoded.admitted_tags(), 0],
        Heap::ThisStore => [0, a_hole, decoded.hole, decoded.admitted_tags(), 0],
        Heap::ThisSite | Heap::ThisChain => [dst_hole, upper, decoded.hole, 0, 0],
        Heap::Site | Heap::SiteChain => [object, upper, decoded.hole, 0, 0],
        Heap::Held => [object, folded, decoded.hole, 0, 0],
        Heap::ThisHeld => [dst_hole, folded, decoded.hole, 0, 0],
        _ => ic_site_holes(decoded, heap, [base, a_hole, object, upper])?,
    }))
}

/// The holes of an inline-cache site row (`Heap::IcGet` and the other `Ic` rows): the receiver and offset holes, the
/// atom and the cache entry's words, as the row reads them. `holes` is `[base, a_hole, object, upper]`.
fn ic_site_holes(
    decoded: &Decoded,
    heap: Heap,
    [base, a_hole, object, upper]: [u64; 4],
) -> Option<[u64; HOLES]> {
    let ic = decoded.ic.unwrap_or_default();
    Some(match heap {
        Heap::IcGet | Heap::IcKnownGet => {
            [object, upper, ic & u64::from(u32::MAX), ic >> u32::BITS, 0]
        }
        Heap::IcSet { .. }
        | Heap::IcKnownSet {
            admitted: false, ..
        } => [
            base,
            a_hole,
            u64::from(decoded.atom.unwrap_or_default()),
            ic & u64::from(u32::MAX),
            ic >> u32::BITS,
        ],
        // An admitted store takes no atom test, so its shape is hole 2 (`slot_store::proved_known_store`) and the offset hole 3.
        Heap::IcKnownSet { admitted: true, .. } => {
            [base, a_hole, ic & u64::from(u32::MAX), ic >> u32::BITS, 0]
        }
        _ => return flat_ic_site_holes(decoded, heap, [base, a_hole, object, upper]),
    })
}

/// The holes of a flat inline-cache row (`Heap::IcKnownGetFlat` and `Heap::IcKnownSetFlat`). The flat rows
/// read no shape: the offset follows the atom where the store tests it (`IcKnownSetFlat`), else leads.
fn flat_ic_site_holes(
    decoded: &Decoded,
    heap: Heap,
    [base, a_hole, object, upper]: [u64; 4],
) -> Option<[u64; HOLES]> {
    let ic = decoded.ic.unwrap_or_default();
    Some(match heap {
        Heap::IcKnownGetFlat => [object, upper, 0, ic >> u32::BITS, 0],
        Heap::IcKnownSetFlat {
            admitted: false, ..
        } => [
            base,
            a_hole,
            u64::from(decoded.atom.unwrap_or_default()),
            ic >> u32::BITS,
            0,
        ],
        Heap::IcKnownSetFlat { admitted: true, .. } => [base, a_hole, ic >> u32::BITS, 0, 0],
        _ => return None,
    })
}

/// The hole values of a heap row of `decoded`, given its holes of destination, first and second operand.
pub(crate) fn heap_holes(
    decoded: &Decoded,
    homes: &Homes,
    heap: Heap,
    entry: bool,
    holes @ [dst_hole, a_hole, b_hole]: [u64; 3],
) -> [u64; HOLES] {
    let base = if entry {
        decoded.hole
    } else {
        decoded.base.map_or(0, |register| {
            u64::from(homes.orig[usize::from(register)]) * SLOT
        })
    };
    site_holes(decoded, heap, base, holes)
        .or_else(|| global_holes(decoded, heap, holes))
        .or_else(|| slot_holes(heap, dst_hole, a_hole))
        .or_else(|| test_holes(decoded, heap, dst_hole, a_hole))
        .unwrap_or_else(|| {
            padded_holes(match heap {
                Heap::Store | Heap::TypedStore(_) => [base, a_hole, b_hole],
                Heap::This => [dst_hole, 0, 0],
                Heap::Index | Heap::TypedIndex(_) if entry => [dst_hole, decoded.hole, b_hole],
                // A narrow element decodes through the upper-word table (`elements::record_element`).
                Heap::Index => {
                    return padded_holes([
                        dst_hole,
                        a_hole,
                        b_hole,
                        0,
                        quench_runtime::value::NarrowLayout::upper_words() as u64,
                    ]);
                }
                Heap::Field | Heap::TypedLength => [dst_hole, decoded.hole, 0],
                Heap::Instanceof => {
                    let link = decoded
                        .instanceof
                        .map_or(0, |(_, fact)| u64::from(fact.link));
                    [
                        dst_hole | a_hole << numeric::site_bits::SITE_OBJECT_AT,
                        b_hole | link << numeric::site_bits::HELD_LINK_AT,
                        decoded.hole,
                    ]
                }
                _ => [dst_hole, a_hole, b_hole],
            })
        })
}

/// The holes of a heap row that tests a value: its type, identity or liveness.
fn test_holes(decoded: &Decoded, heap: Heap, dst_hole: u64, a_hole: u64) -> Option<[u64; HOLES]> {
    Some(padded_holes(match heap {
        Heap::TypeofIs { index, .. } => [dst_hole, a_hole, u64::from(index)],
        Heap::Identity => [0, a_hole, decoded.hole],
        Heap::TypeofString => [dst_hole, a_hole, decoded.hole],
        Heap::Live => [0, decoded.hole, 0],
        _ => return None,
    }))
}

/// The holes of a heap row addressed by a frame or environment slot.
fn slot_holes(heap: Heap, dst_hole: u64, a_hole: u64) -> Option<[u64; HOLES]> {
    Some(padded_holes(match heap {
        Heap::Capture(slot) | Heap::EnvLocal(slot) => {
            [dst_hole, u64::from(slot), u64::from(slot) * SLOT]
        }
        Heap::LoadLocal(slot) | Heap::LoadChecked(slot) => [dst_hole, u64::from(slot), 0],
        Heap::StoreLocal(slot) | Heap::StoreChecked(slot) => [0, a_hole, u64::from(slot)],
        Heap::CaptureSet(slot) | Heap::EnvStore(slot) | Heap::EnvDefine(slot) => {
            [a_hole, u64::from(slot), u64::from(slot) * SLOT]
        }
        _ => return None,
    }))
}

/// The plan of a heap row, given its (place, hole) of destination, first and second operand; a row
/// that defines a second register (a name call's receiver) has its definition run after it.
fn heap_plan(
    decoded: &Decoded,
    homes: &Homes,
    heap: Heap,
    pc: u32,
    [(dst, dst_hole), (a, a_hole), (b, b_hole)]: [(Place, u64); 3],
) -> Result<Planned, String> {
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
    let row = HeapRow {
        heap,
        dst,
        a,
        b,
        entry,
    };
    let planned = planned_heap_row(decoded, homes, row, holes, pc)?;
    ic_plan(
        decoded,
        homes,
        heap,
        pc,
        [(dst, dst_hole), (a, a_hole)],
        planned,
    )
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
) -> Result<Planned, String> {
    let mut planned = Planned {
        node: Some(Node::Heap(row.code())),
        ..Planned::single(
            base_rows::stencil(row)?,
            holes,
            row.heap.continues_at_taken().then_some(pc + 1),
            Some(pc),
        )
    };
    if let Some(receiver) = decoded.also {
        planned.post.push(receiver_row(homes, receiver, pc)?);
    }
    Ok(planned)
}

/// The row that leaves at the next instruction unless the object register at frame offset `receiver` is
/// a direct object (`Heap::IcProof`).
fn proof_row(receiver: u64, pc: u32) -> Result<Planned, String> {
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
) -> Result<(numeric::Row, &'static Stencil), String> {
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
}

/// The prototype-held entries of a method site (`Known::reads`): each load that one holder value a `folded_read` takes,
/// as a Held row over the receiver (`Heap::Held`: the receiver's exact shape and prototype link, then the value the holder
/// held at compile time, into `scratch`). The holder is listed in `Layout::holders`, so a change of its values retires the
/// body; a call's direct row compares the value by identity. Empty where the receiver is not framed, or the site records none.
pub(crate) fn chain_reads(
    layout: &Layout,
    receiver: Register,
    cache: u16,
    scratch: Register,
) -> Vec<ChainRead> {
    let Some(reads) = layout.reads else {
        return Vec::new();
    };
    if layout.homes.place(receiver) != Place::Mem {
        return Vec::new();
    }
    let row = HeapRow {
        heap: Heap::Held,
        dst: Place::Mem,
        a: Place::Mem,
        b: Place::Mem,
        entry: false,
    };
    reads(cache)
        .into_iter()
        .filter_map(|load| chain_read(load, receiver, scratch, row))
        .take(crate::compiled::tier_policy::POLYMORPHISM)
        .collect()
}

/// The chain read one native field load answers for a method call's receiver, where the load names a
/// holder and an inherited value of a chain (`chain_reads`).
fn chain_read(
    load: NativeFieldLoad,
    receiver: Register,
    scratch: Register,
    row: HeapRow,
) -> Option<ChainRead> {
    let (holder, inherited) = (load.holder?, load.inherited?);
    let ([(link, value)], Some(chain)) = (inherited.values(), inherited.chains().next()) else {
        return None;
    };
    if load.function_shape {
        return None;
    }
    let folded = Folded {
        shape: load.shape,
        link: *link,
        holder,
        depth: chain.depth,
    };
    let object = u64::from(scratch) * SLOT
        | u64::from(receiver) * SLOT << numeric::site_bits::SITE_OBJECT_AT;
    let holes = padded_holes([object, folded.word(), value.to_bits(), 0, 0]);
    Some(ChainRead {
        callee: value.to_bits(),
        holder,
        stencil: base_rows::stencil(row).ok()?,
        holes,
    })
}

/// The site read of a method call's callee (`call_plan::Method`): the field cache entry `cache` answers for the
/// receiver register `receiver`, written to the frame slot of `scratch`, where the call's direct row checks it. A miss
/// leaves with nothing written (`Exit::At` the call), so the interpreter runs the call instruction again.
pub(crate) fn method_read(
    receiver: Register,
    cache: u16,
    scratch: Register,
) -> Result<(&'static Stencil, [u64; HOLES]), String> {
    let row = HeapRow {
        heap: Heap::Site,
        dst: Place::Mem,
        a: Place::Mem,
        b: Place::Mem,
        entry: false,
    };
    let (dst_hole, a_hole) = (u64::from(scratch) * SLOT, u64::from(receiver) * SLOT);
    let object = dst_hole | a_hole << numeric::site_bits::SITE_OBJECT_AT;
    let upper = quench_runtime::value::NarrowLayout::upper_words() as u64;
    let entry = super::decode::site_read_row(receiver, cache, scratch).hole;
    Ok((
        base_rows::stencil(row)?,
        padded_holes([object, upper, entry, 0, 0]),
    ))
}

/// The row of `decoded` at `pc`, which takes general semantics where `general` and the speculation of
/// its feedback `variant`; a backward jump takes the poll row the layout's ending names.
pub(crate) fn plan(
    decoded: &Decoded,
    layout: &Layout,
    pc: u32,
    (general, variant): (bool, Variant),
    helpers: LaneHelpers,
) -> Result<Planned, String> {
    planned_row(decoded, layout, pc, (general, variant), helpers)
}

/// `plan` before an image body's misses are taken to the step helper.
fn planned_row(
    decoded: &Decoded,
    layout: &Layout,
    pc: u32,
    (general, variant): (bool, Variant),
    helpers: LaneHelpers,
) -> Result<Planned, String> {
    if decoded.step.is_some() {
        return plan_step(decoded, layout, pc, helpers);
    }
    let homes = &layout.homes;
    let (a, a_hole) = operand(homes, decoded.a);
    let (b, b_hole) = operand(homes, decoded.b);
    let (dst, dst_hole) = operand(homes, decoded.dst.map(Source::Register));
    let ((a, a_hole), (b, b_hole)) = double_operands(decoded, dst, (a, a_hole), (b, b_hole));
    if let Some(heap) = decoded.heap {
        return heap_row(
            decoded,
            layout,
            pc,
            helpers,
            heap,
            [(dst, dst_hole), (a, a_hole), (b, b_hole)],
        );
    }
    // A frame slot the int32 proof holds reads as the int32 its low bits hold, with no tag test (`proven_int_operands`).
    // A kind whose library holds no MemInt row for that operand keeps the tested read.
    let proven_a = proven_int_place(a, decoded.int_a);
    let proven_b = proven_int_place(b, decoded.int_b);
    if (proven_a, proven_b) != (a, b)
        && let Ok(planned) = number_plan(
            decoded,
            layout,
            pc,
            (general, variant, helpers),
            [(dst, dst_hole), (proven_a, a_hole), (proven_b, b_hole)],
        )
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
/// code folds. Applies where a register operand is a pinned double and the row is no heap row.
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
    let floats = [dst, a, b]
        .iter()
        .any(|place| matches!(place, Place::PinF(_)))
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
) -> Result<Planned, String> {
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
/// store's PC with nothing written, as a failed store guard does (`Exit::Spilling`), and a hit falls into the store.
fn stores_guard(pc: u32) -> Result<Planned, String> {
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

#[path = "plan/numbers.rs"]
mod numbers;
use self::numbers::*;
#[path = "plan/ic.rs"]
mod ic;
use self::ic::*;

/// Whether `place` holds a number the row reads or writes in a register or as an int32 in memory, not a tagged word.
pub(crate) fn holds_number(place: Place) -> bool {
    matches!(place, Place::Pin(_) | Place::PinF(_) | Place::MemInt)
}

/// A leave row: the stub that tags the pinned registers back and returns `word`.
pub(crate) fn leave_row(code: Vec<u8>) -> Stencil {
    Stencil {
        raw_len: code.len(),
        hot_len: code.len(),
        code,
        relocs: Vec::new(),
        imm32: Vec::new(),
        next_jump: None,
        tail_len: 0,
    }
}
