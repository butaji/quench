//! A leaf on a plain private literal has the same data-property proof
//! whether its parent projection was a separate row or a nested site.
use super::{Abstract, Access, Atom, Effect, FieldBase, FieldLookup, Slot, Snapshot, Store, Stored, views};
use crate::staged::program_set::ProgramSet;

fn own(stage: &Abstract, base: Slot, atom: Atom) -> Option<()> {
    let site = views::single(stage, base)?;
    stage.plain_indexed_literal(site)?;
    (stage.literal_keys(site)?.contains(&atom) && stage.data_field(site, atom)).then_some(())
}

pub(super) fn silent(stage: &Abstract, row: &Snapshot) -> bool {
    match row.effect {
        Some(Effect::Constant(_)) => true,
        Some(Effect::Field { base, atom, access: Access::Read(..) }) => own(stage, base, atom).is_some(),
        _ => false,
    }
}

#[cold]
pub(super) fn producer(stored: &[Stored], site: super::Site) -> Option<u32> {
    stored.iter().find_map(|fact| match *fact {
        Stored::Receiver(at, producer) if at == site => Some(producer),
        _ => None,
    })
}

/// A fused read uses the same producer and literal fields as two separate
/// reads. Only an unmodified entry prefix can still see those initial values.
#[cold]
pub(in crate::staged) fn nested(stage: &mut Abstract, set: &ProgramSet<'_>, source: u32, calls: &super::Calls,
    entry: super::guard::Prefix<'_>, rows: &mut [Option<Snapshot>], stored: &[Stored]) -> Option<(super::Register, Slot)> {
    let (&ins, prefix) = entry.code.split_last()?;
    let FieldLookup::Site(index) = ins.field_lookup()? else { return None };
    if set.programs().count() != 1 { return None }
    let path = set.function(source).0.field_sites.get(index)?;
    let (before, rest) = rows.split_at_mut(prefix.len());
    let row = rest.first_mut()?.as_mut()?;
    if path.base != FieldBase::THIS || path.sink.is_some() || row.effect.is_some() { return None }
    let parent = views::single(stage, row.this)?;
    let id = producer(stored, parent)?;
    Store::private_field(stage, parent, path.first.0)?;
    unchanged(stage, entry, before, stored)?;
    let value = initial(stage, calls, id, parent, path.first.0, path.second?.0)?;
    let dst = ins.defined_register()?;
    row.effect = Some(Effect::Constant(super::super::fresh::exact_int(value)?));
    Some((dst, value))
}

#[cold]
fn initial(stage: &mut Abstract, calls: &super::Calls, id: u32, parent: super::Site, field: Atom, key: Atom) -> Option<Slot> {
    stage.watch(super::super::readers::Location::InitialFields(id));
    let super::super::fresh::Fresh::Constructed(init) = calls.fresh[id as usize].as_ref()? else { return None };
    let child = init.field(parent, field)?;
    own(stage, child, key)?;
    init.child(views::single(stage, child)?, key)
}

#[cold]
fn unchanged(stage: &Abstract, entry: super::guard::Prefix<'_>, rows: &[Option<Snapshot>], stored: &[Stored]) -> Option<()> {
    for (pc, ins) in entry.prior(rows) {
        if ins.op() != super::Op::GetField || ins.returns_from_frame() || ins.writes_current_this() { return None }
        let row = rows[pc].as_ref()?;
        if silent(stage, row) { continue }
        let read = super::InitialRead::prove(stage, ins, row, stored)?;
        Store::private_field(stage, read.site, read.atom)?;
    }
    Some(())
}
