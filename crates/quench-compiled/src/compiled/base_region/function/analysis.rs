//! The analysis of a body's stitched rows: the operand kinds, reprs, homes and webs they decode to, and the proofs
//! of their receivers, stores and numbers over the span (`analyse`), with the entry facts those proofs leave.

use super::*;
use super::super::arg_facts::ExactShape;
use quench_facts::call_facts::ReturnFact;
use super::super::declared::EntryGuard;

/// The rows of a body once the analysis has proved them (`analyse`), with the layout they are placed by.
pub(super) struct Analysed {
    pub(super) decoded: Vec<Decoded>,
    pub(super) kinds: Vec<Option<OperandKinds>>,
    pub(super) reprs: Reprs,
    pub(super) homes: Homes,
    pub(super) webs: Webs,
    pub(super) stores: bool,
    pub(super) returns: ReturnFact,
    pub(super) facts: EntryFacts,
}

/// The captured identities of the callees the region's calls read, sorted and distinct (`Layout::identities`).
pub(super) fn captured_identities(sites: &Sites, region: &LoopRegion) -> Vec<(u16, u64)> {
    let mut identities: Vec<(u16, u64)> = sites
        .callees
        .captured_identities(region.header as usize..=region.backedge as usize)
        .collect();
    identities.sort_unstable();
    identities.dedup();
    identities
}

/// The inputs the proof phases of a body's rows share: the region and its spec, the function and its ending, the
/// stitched rows, and the span with the rows it reaches.
pub(super) struct Proofs<'a> {
    pub(super) region: &'a LoopRegion,
    pub(super) spec: &'a BodySpec<'a>,
    pub(super) function: &'a Function,
    pub(super) ending: Ending,
    pub(super) stitched: &'a Stitched,
    pub(super) span: &'a Span<'a>,
    pub(super) reached: &'a BitSet,
}

/// Decodes the stitched rows, and proves the operand types, receiver shapes and stores of the decoded rows over the span
/// (`analyze`, `proofs::prove`), with what the body returns; a region that interprets a row in its loop is an error.
pub(super) fn analyse(
    ctx: &Proofs<'_>,
    rows: Vec<Decoded>,
    (prototypes, shapes, guards): (&[ClassProto], &[ShapeProto], &[EntryGuard]),
    helpers: LaneHelpers,
) -> Result<Analysed, Refusal> {
    let (kinds, reprs, homes, webs, mut decoded) = decode_rows(ctx, rows);
    let (stores, returns) = prove(ctx, (prototypes, shapes, guards), &homes, &mut decoded);
    // Ahead images cover every function, including ones the live tiers would decline.
    if helpers != LaneHelpers::Ahead {
        check_interpreted(ctx, &decoded)?;
    }
    let facts = entry_facts(ctx, (&homes, &webs), &mut decoded, &kinds);
    Ok(Analysed {
        decoded,
        kinds,
        reprs,
        homes,
        webs,
        stores,
        returns,
        facts,
    })
}

/// The first phase of `analyse`: the rows' operand kinds, reprs, homes and webs over the span, with the rows
/// the stitched origins and the declared feedback admit.
pub(super) fn decode_rows(
    ctx: &Proofs<'_>,
    mut rows: Vec<Decoded>,
) -> (Vec<Option<OperandKinds>>, Reprs, Homes, Webs, Vec<Decoded>) {
    let (spec, stitched) = (ctx.spec, ctx.stitched);
    super::super::exact::promote(
        ctx.function,
        &spec.known.program.constants,
        &stitched.origins,
        &mut rows,
    );
    let kinds = row_kinds(ctx.region, &stitched.origins, spec.kinds, &stitched.feedback);
    typed_rows(ctx.region, &stitched.origins, spec.typed, &mut rows);
    let seen = super::super::declared::seen(ctx.function, ctx.ending, spec.seen);
    let (reprs, homes, webs, mut decoded) = analyze(
        ctx.span,
        &rows,
        (
            widened_rows(&stitched.origins, &stitched.frames, spec.widened).as_slice(),
            kinds.as_slice(),
        ),
        &seen,
    );
    feedback_admits(&mut decoded, &kinds, spec.known.fields);
    (kinds, reprs, homes, webs, decoded)
}

/// The second phase of `analyse`: the receiver shapes and the stores the decoded rows prove over the span.
/// Returns whether a store is admitted on the run's stores word, and what the body returns (`proofs::prove`).
pub(super) fn prove(
    ctx: &Proofs<'_>,
    (prototypes, shapes, guards): (&[ClassProto], &[ShapeProto], &[EntryGuard]),
    homes: &Homes,
    decoded: &mut [Decoded],
) -> (bool, ReturnFact) {
    let shaped: Vec<Register> = prototypes.iter().map(|proto| proto.register).collect();
    let objects = entry_objects(guards, prototypes, shapes);
    let loops: Vec<Register> = shapes.iter().map(|proto| proto.register).collect();
    let layouts = entry_layouts(prototypes, shapes);
    // The slot-type proofs a row keeps (`Decoded::typed`) are settled before the receiver proofs, which an object read's
    // destination joins (`proofs::typed_object`).
    super::super::repr::keep_typed_reads(homes, decoded);
    let returns = proofs::prove(
        ctx.span,
        &ctx.stitched.origins,
        decoded,
        ctx.reached,
        &objects,
        &shaped,
        &loops,
        &layouts,
        &exact_shapes(prototypes, shapes),
    );
    // The run's stores word is checked at the entry where a store is admitted on it (`Heap::Stores`); a store that re-reads
    // the word itself (`Decoded::recheck`) needs no entry test, and the stores after it are admitted by that test.
    (decoded.iter().any(|row| row.admitted && !row.recheck), returns)
}

/// The direct objects the entry seeds: the declared ones the caller guarantees, and each shape-checked receiver (`Heap::Shape`).
fn entry_objects(guards: &[EntryGuard], prototypes: &[ClassProto], shapes: &[ShapeProto]) -> Vec<Register> {
    super::super::declared::exact_objects(guards, prototypes)
        .into_iter()
        .chain(shapes.iter().map(|proto| proto.register))
        .collect()
}

/// The layouts of the entry's checked receivers, each with its register.
fn entry_layouts(prototypes: &[ClassProto], shapes: &[ShapeProto]) -> Vec<(Register, LayoutId)> {
    prototypes
        .iter()
        .filter_map(|proto| Some((proto.register, proto.layout?)))
        .chain(shapes.iter().filter_map(|proto| Some((proto.register, proto.layout?))))
        .collect()
}

/// The exact shape each receiver the entry checks holds (`proofs::settle`), with no layout (the proofs supply it): a class-typed receiver's with its link, a loop
/// receiver's without.
fn exact_shapes(prototypes: &[ClassProto], shapes: &[ShapeProto]) -> Vec<(Register, ExactShape)> {
    let class = prototypes.iter().map(|proto| {
        let shape = ExactShape {
            shape: proto.shape,
            link: Some(proto.link),
            layout: None,
        };
        (proto.register, shape)
    });
    let loops = shapes.iter().map(|proto| {
        let shape = ExactShape {
            shape: proto.shape,
            link: None,
            layout: None,
        };
        (proto.register, shape)
    });
    class.chain(loops).collect()
}

/// Report the original instruction even when stitching expanded earlier rows.
fn check_interpreted(ctx: &Proofs<'_>, decoded: &[Decoded]) -> Result<(), Refusal> {
    let rows = decoded
        .iter()
        .enumerate()
        .filter(|(k, _)| ctx.reached.contains(*k))
        .map(|(k, row)| (k, interprets(row), row.target));
    if let Some(at) = interpreted_loop(ctx.ending, rows) {
        return Err(Refusal::Interprets(match ctx.stitched.origins.get(at) {
            Some(Origin::Caller(pc)) => ctx.function.instructions().nth(*pc as usize).map(|i| i.op()),
            _ => None,
        }));
    }
    Ok(())
}

/// Stores each row's proven int bounds, over the span.
pub(super) fn assign_int_bounds(
    ctx: &Proofs<'_>,
    decoded: &mut [Decoded],
    (homes, webs): (&Homes, &Webs),
) {
    let ints = numbers::proven_int_operands(
        ctx.span,
        decoded,
        ctx.reached,
        homes,
        webs,
        &ctx.spec.key,
        ctx.ending,
        &ctx.stitched.entries,
    );
    for (row, (int_a, int_b)) in decoded.iter_mut().zip(ints) {
        (row.int_a, row.int_b) = (int_a, int_b);
    }
}

/// The rows a body's span reaches, and the rows themselves: an unreached row is a leave. An image body whose first
/// record leaves is refused, since the lane's interpreter would run it.
pub(super) fn reached_rows(
    stitched_rows: &mut Vec<Decoded>,
    span: &Span,
    ending: Ending,
    helpers: LaneHelpers,
) -> Result<(Vec<Decoded>, BitSet), Refusal> {
    let reached = reachable(span, stitched_rows)?;
    // An image body covers every function of its program: one whose first record leaves runs it in the lane's interpreter.
    if ending == Ending::Body
        && stitched_rows[0].step == Some(Step::Leave)
        && helpers != LaneHelpers::Ahead
    {
        return Err(Refusal::Control);
    }
    let rows = std::mem::take(stitched_rows)
        .into_iter()
        .enumerate()
        .map(|(k, row)| {
            if !reached.contains(k) {
                Decoded::step(Step::Leave, None)
            } else {
                row
            }
        })
        .collect();
    Ok((rows, reached))
}
