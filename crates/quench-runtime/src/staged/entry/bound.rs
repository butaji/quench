//! The only path from a live cache site to a slot. Binding checks table presence
//! once per sequence. Each link proves the current receiver before branching.
use super::*;

pub(super) struct BoundSites<'a, S: ArenaStage> {
    stage: &'a mut S,
    entries: S::Word,
    records: S::Word,
    miss: S::Miss,
}

/// Created only by `resolve`. A match is consumed by the link that asked for it.
struct Matched<W> {
    id: W,
    record: Shaped<W>,
    entry: W,
}

impl<'a, S: ArenaStage> BoundSites<'a, S> {
    #[inline(always)]
    pub(super) fn bind(
        stage: &'a mut S,
        (entries, records): (S::Word, S::Word),
        miss: S::Miss,
    ) -> Option<Self> {
        for base in [entries, records] {
            let present = stage.ne_imm(base, 0u32);
            stage.guard(present, miss)?;
        }
        Some(Self {
            stage,
            entries,
            records,
            miss,
        })
    }

    #[inline(always)]
    fn resolve(&mut self, object: S::Word, offset: S::Imm) -> Option<Matched<S::Word>> {
        let (id, record) = direct_record(self.stage, self.records, object, self.miss)?;
        let entry = self.stage.add_imm(self.entries, offset);
        let record = receiver_matches(self.stage, record, entry, self.miss)?;
        Some(Matched { id, record, entry })
    }

    /// Fixed arity lets each projection unroll the links. A miss ends the sequence.
    #[inline(always)]
    fn seq<const N: usize>(
        mut self,
        mut object: S::Word,
        offsets: [S::Imm; N],
        link: impl Fn(&mut Self, Matched<S::Word>) -> Option<S::Word>,
    ) -> Option<S::Word> {
        for offset in offsets {
            let matched = self.resolve(object, offset)?;
            object = link(&mut self, matched)?;
        }
        Some(object)
    }

    #[inline(always)]
    fn require_own(&mut self, matched: &Matched<S::Word>) -> Option<()> {
        let own = own_entry(self.stage, matched.entry);
        self.stage.guard(own, self.miss)
    }

    #[inline(always)]
    pub(super) fn own_read<const N: usize>(
        self,
        object: S::Word,
        offsets: [S::Imm; N],
    ) -> Option<S::Word> {
        self.seq(
            object,
            offsets,
            #[inline(always)]
            |sites, matched| {
                sites.require_own(&matched)?;
                own_entry_value(sites.stage, matched.record, matched.entry, sites.miss)
            },
        )
    }

    /// An own write additionally needs the record id for its barrier.
    #[inline(always)]
    pub(super) fn own_store(
        mut self,
        object: S::Word,
        offset: S::Imm,
        write: impl FnOnce(&mut S, S::Word, S::Word, S::Word) -> Option<()>,
    ) -> Option<()> {
        let matched = self.resolve(object, offset)?;
        self.require_own(&matched)?;
        let slot = entry_slot(self.stage, matched.entry);
        write(self.stage, matched.id, matched.record.record(), slot)
    }

    #[cfg(any(stencil_build, test))]
    #[inline(always)]
    pub(super) fn lookup<const N: usize>(
        self,
        object: S::Word,
        offsets: [S::Imm; N],
    ) -> Option<S::Word> {
        self.seq(
            object,
            offsets,
            #[inline(always)]
            |sites, matched| {
                let Matched { record, entry, .. } = matched;
                let own = own_entry(sites.stage, entry);
                sites.stage.choose_leaving(
                    own,
                    #[inline(always)]
                    |stage| own_entry_value(stage, record, entry, sites.miss),
                    #[inline(always)]
                    |stage| holder_entry_value(stage, sites.records, record, entry, sites.miss),
                )
            },
        )
    }
}

/// Guards that the record at `record` has the receiver shape the entry at `entry` stores.
#[inline(always)]
fn receiver_matches<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    entry: S::Word,
    miss: S::Miss,
) -> Option<Shaped<S::Word>> {
    shape_matches(
        stage,
        record,
        entry,
        (ENTRY.receiver_offset, ENTRY.receiver_complement),
        miss,
    )
}

/// Whether the entry at `entry` is an own entry: its holder word is the stored own holder.
#[inline(always)]
fn own_entry<S: Stage>(stage: &mut S, entry: S::Word) -> S::Cond {
    let stored = stage.load_u32(
        Region::HeapMeta.mutable(),
        entry,
        ENTRY.holder_offset as i32,
    );
    stage.eq_imm(
        stored,
        u64::from(ENTRY.holder_complement ^ ENTRY.own_holder),
    )
}

/// The slot the entry at `entry` names.
#[inline(always)]
fn entry_slot<S: Stage>(stage: &mut S, entry: S::Word) -> S::Word {
    let slot = stage.load_u32(Region::HeapMeta.mutable(), entry, ENTRY.slot_offset as i32);
    stage.and_imm(slot, u64::from(u16::MAX))
}

/// The value an own entry at `entry` (an address) names in the object record at `record`:
/// `None` (leaving at `miss`) where the record's exact shape is not the entry's. A record whose
/// extras displaced its values (an intrinsic such as `Math`, a prototype) answers from them
/// (`holder_value`). The entry stores each of its words complemented against the empty entry, so
/// a shape equal to the record's shape complemented is the guard.
#[inline(always)]
fn own_entry_value<S: ArenaStage>(
    stage: &mut S,
    shaped: Shaped<S::Word>,
    entry: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let record = shaped.record();
    let slot = entry_slot(stage, entry);
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    let plain = plain_payload(stage, payload);
    stage.choose_leaving(
        plain,
        #[inline(always)]
        |stage| plain_slot(stage, record, payload, slot, miss),
        #[inline(always)]
        |stage| holder_value(stage, record, slot, miss),
    )
}

/// The value a prototype-held entry at `entry` names for the object record at `record`
/// (`Vm::ordinary_holder_entry_value`): the receiver's shape is the entry's, its prototype link
/// names an object record of the entry's holder shape, and the value is the holder's at the
/// entry's slot. `None` (leaving at `miss`) for any other receiver, link or holder, so a changed
/// prototype is a miss.
#[inline(always)]
#[cfg(any(stencil_build, test))]
fn holder_entry_value<S: ArenaStage>(
    stage: &mut S,
    records: S::Word,
    shaped: Shaped<S::Word>,
    entry: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let link = crate::staged::object::proto_link(stage, shaped.record());
    let id = crate::staged::object::proto_object_record_id(stage, link, miss)?;
    let holder = crate::staged::object::object_record_at(stage, records, id);
    let holder = shape_matches(
        stage,
        holder,
        entry,
        (ENTRY.holder_offset, ENTRY.holder_complement),
        miss,
    )?;
    let slot = entry_slot(stage, entry);
    holder_value(stage, holder.record(), slot, miss)
}
