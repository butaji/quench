//! A leaf on a plain private literal has the same data-property proof
//! whether its parent projection was a separate row or a nested site.
use super::{Abstract, Access, Atom, Effect, FieldBase, FieldLookup, Slot, Snapshot, Store, Stored, views};
use crate::staged::program_set::ProgramSet;

pub(super) fn own(stage: &Abstract, base: Slot, atom: Atom) -> Option<()> {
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
/// reads. Both use the last private definition on the selected path.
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
    let dst = ins.defined_register()?;
    let field = super::InitialRead { producer: id, site: parent, atom: path.first.0, base: row.this, dst };
    let definition = field.definition(stage, entry, before, stored, &calls.proofs)?;
    let value = definition.read(stage, calls, &field, path.second?.0)?;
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

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Definition {
    Entry,
    Assigned(Slot),
}

impl Definition {
    fn read(self, stage: &mut Abstract, calls: &super::Calls, field: &super::InitialRead, key: Atom) -> Option<Slot> {
        Store::private_field(stage, field.site, field.atom)?;
        match self {
            Self::Entry => initial(stage, calls, field.producer, field.site, field.atom, key),
            Self::Assigned(child) => {
                own(stage, child, key)?;
                Some(stage.read_field(child, key, &[]))
            }
        }
    }
}

impl super::InitialRead {
    /// A same-field store kills the entry fact. Only a proven plain record
    /// may replace it. Sibling writes leave the selected definition intact.
    #[cold]
    pub(super) fn definition(&self, stage: &Abstract, path: super::guard::Prefix<'_>,
        rows: &[Option<Snapshot>], stored: &[Stored], proofs: &super::quiet::Proofs) -> Option<Definition> {
        use super::Op;
        let nested = matches!(path.code.last()?.field_lookup()?, FieldLookup::Site(_));
        let mut result = Definition::Entry;
        for (pc, ins) in path.prior(rows) {
            if nested && ins.op() == Op::SetIndex { return None }
            if !super::Update::is_store(ins.op()) {
                self.preserves(stage, pc, ins, rows, stored, proofs)?;
                continue;
            }
            if ins.returns_from_frame() || ins.writes_current_this() || super::clobbers_receiver(stage, ins) { return None }
            let (site, atom, value) = super::Update::receiver_store(stage, ins, rows[pc].as_ref()?)?;
            if site != self.site { return None }
            if atom == self.atom {
                stage.plain_indexed_literal(views::single(stage, value)?)?;
                result = Definition::Assigned(value);
            }
        }
        Some(result)
    }
}
