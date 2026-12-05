//! The analysis of a body's stitched rows: the operand kinds, reprs, homes and webs they decode to, and the proofs
//! of their receivers, stores and numbers over the span (`analyse`), with the entry facts those proofs leave.

use super::*;

/// The rows of a body once the analysis has proved them (`analyse`), with the layout they are placed by.
pub(super) struct Analysed {
    pub(super) decoded: Vec<Decoded>,
    pub(super) kinds: Vec<Option<OperandKinds>>,
    pub(super) reprs: Reprs,
    pub(super) homes: Homes,
    pub(super) webs: Webs,
    pub(super) stores: bool,
    pub(super) facts: EntryFacts,
}

/// The facts a body keeps once its rows are proved (`entry_facts`): what it checks at entry and what its rows rely on.
pub(super) struct EntryFacts {
    pub(super) invalidation: Option<usize>,
    pub(super) realm: Option<RealmProof>,
    pub(super) relies: Vec<bool>,
    pub(super) guards: Vec<super::super::declared::EntryGuard>,
    pub(super) numbers: Vec<Register>,
    pub(super) entry_reads: super::super::numbers::EntryReads,
    pub(super) number_held: Vec<bool>,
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
    pub(super) reached: &'a Bits,
}

/// Decodes the stitched rows, and proves the operand types, receiver shapes and stores of the decoded rows over the span
/// (`analyze`, `proofs::prove`); a region that interprets a row in its loop is an error.
pub(super) fn analyse(
    ctx: &Proofs<'_>,
    rows: Vec<Decoded>,
    (prototypes, shapes): (&[ClassProto], &[ShapeProto]),
) -> Result<Analysed, String> {
    let (kinds, reprs, homes, webs, mut decoded) = decode_rows(ctx, rows);
    let stores = prove(ctx, (prototypes, shapes), &homes, &mut decoded);
    check_interpreted(ctx, &decoded)?;
    let facts = entry_facts(ctx, (&homes, &webs), &mut decoded, &kinds);
    Ok(Analysed {
        decoded,
        kinds,
        reprs,
        homes,
        webs,
        stores,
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
    let kinds = row_kinds(ctx.region, &stitched.origins, spec.kinds);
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
/// Returns whether a store is admitted on the run's stores word.
pub(super) fn prove(
    ctx: &Proofs<'_>,
    (prototypes, shapes): (&[ClassProto], &[ShapeProto]),
    homes: &Homes,
    decoded: &mut Vec<Decoded>,
) -> bool {
    let shaped: Vec<Register> = prototypes.iter().map(|proto| proto.register).collect();
    // The entry seeds the direct objects it checks: the declared ones, and each shape-checked receiver (`Heap::Shape`).
    let objects: Vec<Register> = super::super::declared::exact_objects(ctx.function, prototypes)
        .into_iter()
        .chain(shapes.iter().map(|proto| proto.register))
        .collect();
    let loops: Vec<Register> = shapes.iter().map(|proto| proto.register).collect();
    let flat: Vec<Register> = shapes
        .iter()
        .filter(|proto| proto.flat)
        .map(|proto| proto.register)
        .collect();
    // The slot-type proofs a row keeps (`Decoded::typed`) are settled before the receiver proofs, which an object read's
    // destination joins (`proofs::typed_object`).
    super::super::repr::keep_typed_reads(homes, decoded);
    proofs::prove(
        ctx.span,
        decoded,
        ctx.reached,
        &objects,
        &shaped,
        &loops,
        &flat,
    );
    // The run's stores word is checked at the entry where a store is admitted on it (`Heap::Stores`); a store that re-reads
    // the word itself (`Decoded::recheck`) needs no entry test, and the stores after it are admitted by that test.
    decoded.iter().any(|row| row.admitted && !row.recheck)
}

/// A region that interprets a row in its loop is an error.
pub(super) fn check_interpreted(ctx: &Proofs<'_>, decoded: &[Decoded]) -> Result<(), String> {
    if ctx.ending == Ending::Region
        && let Some(generic) = decoded
            .iter()
            .enumerate()
            .find(|(k, row)| ctx.reached.contains(*k) && interprets(row))
    {
        return Err(format!(
            "interprets in the loop: row {} {:?} origin {:?}",
            generic.0,
            generic.1.step,
            ctx.stitched.origins.get(generic.0)
        ));
    }
    Ok(())
}

/// The facts a body keeps once its rows are proved (`EntryFacts`): its invalidation and realm, the entry guards and Numbers
/// its rows rely on (a declared Number's rows rely on its entry guard, and an inlined frame's copies run at a leave), and
/// the operand proofs over the span, whose int bounds the rows take.
pub(super) fn entry_facts(
    ctx: &Proofs<'_>,
    (homes, webs): (&Homes, &Webs),
    decoded: &mut [Decoded],
    kinds: &[Option<OperandKinds>],
) -> EntryFacts {
    let (spec, stitched) = (ctx.spec, ctx.stitched);
    let invalidation = spec.known.invalidation.filter(|_| {
        decoded.iter().any(Decoded::holds_stable) && decoded.iter().any(Decoded::makes_calls)
    });
    // A body proves the realm it was compiled in at its entry, whatever it folds: a program shared by
    // realms enters it only in that one, so a realm switch need not retire it (`LaneMethod::realm_bound`).
    let realm = (ctx.ending == Ending::Body || !stitched.frames.is_empty())
        .then_some(spec.realm)
        .flatten()
        .or_else(|| held_realm(decoded));
    let relies: Vec<bool> = decoded.iter().map(|row| row.relies).collect();
    let (guards, numbers) = (
        super::super::declared::entry_guards(ctx.function),
        super::super::declared::entry_numbers(ctx.function),
    );
    let (entry_reads, number_held) = number_proofs(ctx, decoded, (homes, webs), kinds, &numbers);
    assign_int_bounds(ctx, decoded, (homes, webs));
    EntryFacts {
        invalidation,
        realm,
        relies,
        guards,
        numbers,
        entry_reads,
        number_held,
    }
}

/// The entry reads and the Number operands the entry proves, over the registers the entry keeps: the declared
/// Numbers and the copied parameters and arguments of an inlined frame.
pub(super) fn number_proofs(
    ctx: &Proofs<'_>,
    decoded: &[Decoded],
    (homes, webs): (&Homes, &Webs),
    kinds: &[Option<OperandKinds>],
    numbers: &[Register],
) -> (super::super::numbers::EntryReads, Vec<bool>) {
    let kept: Vec<Register> = numbers
        .iter()
        .copied()
        .chain(
            ctx.stitched
                .copies
                .iter()
                .flatten()
                .flat_map(|&(param, arg)| [param, arg]),
        )
        .collect();
    let entry_reads = numbers::entry_reads(ctx.span, decoded, homes, kinds, &kept);
    let number_held = numbers::proven_operands(
        ctx.span,
        decoded,
        ctx.reached,
        homes,
        webs,
        &entry_reads,
        kinds,
        ctx.ending,
        &ctx.stitched.entries,
    );
    (entry_reads, number_held)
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
) -> Result<(Vec<Decoded>, Bits), String> {
    let reached = reachable(span, stitched_rows)?;
    // An image body covers every function of its program: one whose first record leaves runs it in the lane's interpreter.
    if ending == Ending::Body
        && stitched_rows[0].step == Some(Step::Leave)
        && helpers != LaneHelpers::Ahead
    {
        return Err("first instruction leaves".to_string());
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
