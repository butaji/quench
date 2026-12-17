//! How each row changes the proofs: what it may reshape, what it writes, establishes or copies.

use super::*;

/// Whether a row's step reshapes what its operand holds: a call's own reshape, else every step but a miss-only one.
fn step_reshapes(row: &Decoded) -> bool {
    match row.step {
        Some(Step::Call(_)) => row.call.reshapes,
        Some(step) => !matches!(step, Step::Guard(_) | Step::Leave | Step::Allocate),
        None => false,
    }
}

/// Whether `row` may change an object's exact shape or prototype link, or run user code that may: an adding, deleting or
/// defining store, a call, a helper step, a read that may run a getter (anything but the held reads and typed or prototype
/// checks), an `instanceof` or `@@hasInstance`, a native's holder call, a checked conversion (`valueOf`). A row that only
/// leaves the body on a miss (`Guard`, `Leave`) or is a numeric row over Numbers, a move or a jump keeps the shape proofs.
pub(super) fn may_reshape(row: &Decoded) -> bool {
    let reads_alone = row.heap.is_some_and(|heap| {
        matches!(
            heap,
            Heap::Held
                | Heap::ThisHeld
                | Heap::Declared
                | Heap::Prototype
                | Heap::Realm
                | Heap::TypedLength
                | Heap::TypedIndex(_)
                | Heap::TypedStore(_)
        )
    });
    (row.heap.is_some() && !reads_alone)
        || step_reshapes(row)
        || row.add.is_some()
        || row.instanceof.is_some()
        || row.holder.is_some()
        || row.global.is_some()
        || row.declined.is_some()
        || row.checked
}

/// Whether `row` runs code that may rewrite the run's stores word through a nested run: a call whose callee may write a
/// slot (`Decoded::call`), or a helper step. An allocation runs no guest code and rewrites no object, so it clears nothing.
pub(super) fn runs_clearing_code(row: &Decoded) -> bool {
    match row.step {
        Some(Step::Call(_)) => row.call.writes_slots,
        _ => row.makes_calls() && row.step != Some(Step::Allocate),
    }
}

/// Whether `row` may rewrite the run's stores word: code that may run in a nested run (`runs_clearing_code`, an
/// `instanceof`, a checked conversion, a declined store's step).
pub(super) fn clears_stores(row: &Decoded) -> bool {
    runs_clearing_code(row) || row.instanceof.is_some() || row.checked || row.declined.is_some()
}

/// The receiver register an inline-cache access names.
pub fn receiver(row: &Decoded) -> Option<Register> {
    row.ic?;
    match row.heap? {
        Heap::Site => row.a.and_then(register_of),
        Heap::SiteStore => row.base,
        _ => None,
    }
}

/// A post-access guard can inspect the original receiver only while its
/// register still holds it. A destructive read may replace it with any value,
/// including null. Its destination needs independent evidence (typed_object).
pub fn surviving_receiver(row: &Decoded) -> Option<Register> {
    receiver(row).filter(|&r| !row.completes && row.dst != Some(r) && !row.also.contains(&Some(r)))
}

/// The register a plain move copies into its destination.
pub(super) fn copied(row: &Decoded) -> Option<Register> {
    move_source(row).and_then(register_of)
}

fn move_source(row: &Decoded) -> Option<Source> {
    (row.kind == Kind::Move && row.heap.is_none() && row.step.is_none() && !row.checked)
        .then_some(row.a)
        .flatten()
}

impl Proved {
    /// A copy owns the value even if the source is overwritten later.
    /// Read its input before the write, including for an overlapping return.
    pub(super) fn record_boolean(&mut self, row: &Decoded, before: &Self) {
        let Some(dst) = row.dst else { return };
        let boolean = match move_source(row) {
            Some(Source::Value(bits)) => Value::from_bits(bits).as_bool().is_some(),
            Some(Source::Register(src)) => before.booleans.contains(&src),
            _ => false,
        };
        if boolean {
            self.booleans.push(dst);
        }
    }
}

/// Whether `row` is an inline-cache access the plan runs with its cache row (`Decoded::takes_ic_row`) whose receiver `held`
/// proves an object of a loop receiver's shape (`loop_held`). Such a row cannot reshape: its cache hit compares the shape
/// the entry checked, and the site row on a miss reads or writes an existing data slot. Only loop receivers qualify: their
/// cache entry's shape is the one every read of the register saw (`osr_compile::loop_shapes`). A class receiver's entry shape
/// is not recorded in the row, so it gets no exemption.
pub(super) fn shape_hit(row: &Decoded, held: &Proved) -> bool {
    row.takes_ic_row()
        && receiver(row)
            .is_some_and(|register| held.holds(register) && held.loop_held.contains(&register))
}

/// What holds after `row`, given what held before it.
pub(super) fn after(row: &Decoded, before: &Proved) -> Proved {
    let mut proved = before.clone();
    if may_reshape(row) {
        reshape(row, before, &mut proved);
    }
    if clears_stores(row) {
        proved.stores = false;
        proved.released |= runs_clearing_code(row);
    }
    // A recheck re-reads the stores word before the store, so the flag holds after it.
    if recheck_store(row, before) {
        proved.stores = true;
        proved.released = false;
    }
    established(&mut proved, row);
    let source = copied(row).map(|source| proved.root(source));
    for written in row.written() {
        proved.write(written);
    }
    allocated(&mut proved, row);
    typed_object(&mut proved, row);
    returns::called(&mut proved, row);
    if let (Some(dst), Some(source)) = (row.dst, source)
        && dst != source
    {
        proved.copies.push((dst, source));
    }
    shape_read(row, &mut proved);
    proved
}

/// The shapes a row that may reshape an object leaves proved: all of them where its receiver's shape is not the one proved,
/// and the class shapes where it stores (a store writes a slot a folded prototype read (`constant_read`) may hold, the loop
/// receivers' layouts staying, the write changing no shape or form).
pub(super) fn reshape(row: &Decoded, before: &Proved, proved: &mut Proved) {
    if !shape_hit(row, before) {
        proved.shapes.clear();
        proved.loop_held.clear();
        proved.layouts.clear();
        if let Some((object, layout)) = relaid(row, before) {
            proved_object(proved, object);
            proved.layouts.push((object, LayoutSet::one(layout)));
        }
    } else if matches!(row.heap, Some(Heap::SiteStore)) {
        proved.shapes.clear();
    }
}

/// The layout an add row leaves its receiver of: where the row is a store with no helper step behind it (`Step::Guard`, so
/// its hit is the only way on) into arena form, the transition's after layout (`Add::site`), which a typed read of the
/// receiver's layout proves as it would (`Proved::layouts`).
pub(super) fn relaid(row: &Decoded, before: &Proved) -> Option<(Register, quench_edge::LayoutId)> {
    let Some(Step::Guard(Heap::Add { .. })) = row.step else {
        return None;
    };
    let add = row.add.filter(|add| add.form == Form::Arena)?;
    Some((before.root(row.base?), add.site.transition.layouts[1]))
}

/// A register the body proved holds a direct object, by an access, an allocation or a typed read the body established.
pub(super) fn proved_object(proved: &mut Proved, register: Register) {
    if !proved.objects.contains(&register) {
        proved.objects.push(register);
    }
    if !proved.established.contains(&register) {
        proved.established.push(register);
    }
}

/// A held read checked its receiver's shape and link, which hold after it (the check left the body otherwise).
pub(super) fn shape_read(row: &Decoded, proved: &mut Proved) {
    if row.class_read
        && let Some(register) = row.a.and_then(register_of)
        && !proved.shapes.contains(&register)
    {
        proved.shapes.push(register);
    }
}

/// The receiver an inline-cache access names is a direct object after it, established by the body.
pub(super) fn established(proved: &mut Proved, row: &Decoded) {
    if let Some(register) = surviving_receiver(row) {
        let root = proved.root(register);
        if !proved.objects.contains(&root) {
            proved.objects.push(root);
        }
        if !proved.established.contains(&root) {
            proved.established.push(root);
        }
    }
}

/// The destination of a typed object read (`Decoded::typed` of the object family, or of one exact shape) is a direct
/// object after it: the inline-cache row's hit delivers a word the slot's dependency holds to be one, and the site row's
/// path tests it (`plan::ic_plan`). The rows after it then test no family for it, as for a receiver the access proved.
pub(super) fn typed_object(proved: &mut Proved, row: &Decoded) {
    let Some(dst) = row.dst.filter(|_| {
        row.typed
            .is_some_and(|dependency| dependency.ty.is_direct_object_family())
    }) else {
        return;
    };
    proved_object(proved, dst);
    if let Some(layouts) = row.typed.and_then(|dependency| dependency.layout) {
        proved.layouts.push((dst, layouts));
    }
}

/// The proof an allocation row leaves: the object it defines is a direct object, as the record `Step::Allocate` makes is,
/// so the rows after it test no family for it. Its exact shape is not proved here (the literal site's shape is a fact the
/// code would have to depend on).
pub(super) fn allocated(proved: &mut Proved, row: &Decoded) {
    if let Some(dst) = row.dst.filter(|_| row.step == Some(Step::Allocate)) {
        proved.objects.push(dst);
        proved.established.push(dst);
    }
}

