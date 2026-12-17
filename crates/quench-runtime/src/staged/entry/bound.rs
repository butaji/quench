//! The only path from a live cache site to a slot. Binding checks table presence
//! once per sequence. Each link proves the current receiver before branching.
use super::*;
use crate::heap::NATIVE_FUNCTION_LAYOUT as FUNCTION;

pub(super) struct BoundSites<'a, S: ArenaStage> {
    stage: &'a mut S,
    entries: S::Word,
    functions: S::Word,
    miss: S::Miss,
}

/// Created only by `resolve`. A match is consumed by the link that asked for it.
struct Matched<W> {
    id: W,
    record: Shaped<W>,
    entry: W,
}

impl<'a, S: ArenaStage> BoundSites<'a, S> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn bind(
        stage: &'a mut S,
        (entries, functions): (S::Word, S::Word),
        miss: S::Miss,
    ) -> Option<Self> {
        let present = stage.ne_imm(entries, 0u32);
        stage.guard(present, miss)?;
        Some(Self {
            stage,
            entries,
            functions,
            miss,
        })
    }

    /// Binds the own sites alone: no function record table, so a read of a function's own field misses.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn bind_own(stage: &'a mut S, entries: S::Word, miss: S::Miss) -> Option<Self> {
        let functions = stage.constant(0);
        Self::bind(stage, (entries, functions), miss)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn resolve<const READ: bool>(
        &mut self,
        object: S::Word,
        offset: S::Imm,
    ) -> Option<Matched<S::Word>> {
        let (id, record) = readable_record(self.stage, self.functions, object, self.miss)?;
        let entry = self.stage.add_imm(self.entries, offset);
        let record = receiver_matches::<S, READ>(self.stage, record, entry, self.miss)?;
        Some(Matched { id, record, entry })
    }

    /// Fixed arity lets each projection unroll the links. A miss ends the sequence.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn seq<const N: usize>(
        mut self,
        mut object: S::Word,
        offsets: [S::Imm; N],
        link: impl Fn(&mut Self, Matched<S::Word>) -> Option<S::Word>,
    ) -> Option<S::Word> {
        for offset in offsets {
            let matched = self.resolve::<true>(object, offset)?;
            object = link(&mut self, matched)?;
        }
        Some(object)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn require_own(&mut self, matched: &Matched<S::Word>) -> Option<()> {
        let own = own_entry(self.stage, matched.entry);
        self.stage.guard(own, self.miss)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn own_read<const N: usize>(
        self,
        object: S::Word,
        offsets: [S::Imm; N],
    ) -> Option<S::Word> {
        self.seq(
            object,
            offsets,
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |sites, matched| {
                sites.require_own(&matched)?;
                own_entry_value(sites.stage, matched.record, matched.entry, sites.miss)
            },
        )
    }

    /// An own write additionally needs the record id for its barrier, so the object must be a
    /// direct object: a function's record has no object record id of its own.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn own_store(
        mut self,
        object: S::Word,
        offset: S::Imm,
        write: impl FnOnce(&mut S, S::Word, S::Word, S::Word) -> Option<()>,
    ) -> Option<()> {
        let direct = super::super::value::is_kind(
            self.stage,
            object,
            super::super::value::Kind::DirectObject,
        );
        self.stage.guard(direct, self.miss)?;
        let matched = self.resolve::<false>(object, offset)?;
        self.require_own(&matched)?;
        let slot = entry_slot(self.stage, matched.entry);
        write(self.stage, matched.id, matched.record.record(), slot)
    }

        #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn lookup<const N: usize>(
        self,
        object: S::Word,
        offsets: [S::Imm; N],
    ) -> Option<S::Word> {
        self.seq(
            object,
            offsets,
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |sites, matched| {
                let Matched { record, entry, .. } = matched;
                let own = own_entry(sites.stage, entry);
                sites.stage.choose_leaving(
                    own,
                    #[cfg_attr(not(quench_unoptimized), inline(always))]
                    |stage| own_entry_value(stage, record, entry, sites.miss),
                    #[cfg_attr(not(quench_unoptimized), inline(always))]
                    |stage| holder_entry_value(stage, record, entry, sites.miss),
                )
            },
        )
    }
}

/// The id and record whose own properties a read of `object` takes: a direct object's in the object
/// record table, or, where the function record table `functions` is present, a function's `Object`
/// (`FUNCTION.object_offset`), which a cache entry keys by its shape as any object's. `None`
/// (leaving at `miss`) for any other word.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn readable_record<S: ArenaStage>(
    stage: &mut S,
    functions: S::Word,
    object: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let direct = super::super::value::is_kind(stage, object, super::super::value::Kind::DirectObject);
    // This edge also accepts functions. Keep the full payload until the family is known.
    let id = stage.and_imm(object, u64::from(u32::MAX));
    let record = stage.choose_leaving(
        direct,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| Some(super::super::object::object_record_at(stage, id)),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| function_record(stage, functions, object, id, miss),
    )?;
    Some((id, record))
}

/// The `Object` of the function `object` names, whose id is `id`, in the function record table
/// `functions`: `None` (leaving at `miss`) where `object` is no function or the table is absent.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn function_record<S: ArenaStage>(
    stage: &mut S,
    functions: S::Word,
    object: S::Word,
    id: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let function =
        super::super::value::is_kind(stage, object, super::super::value::Kind::DirectFunction);
    stage.guard(function, miss)?;
    let present = stage.ne_imm(functions, 0u32);
    stage.guard(present, miss)?;
    let offset = stage.mul_imm(id, FUNCTION.record_size as u64);
    let record = stage.add(functions, offset);
    Some(stage.add_imm(record, FUNCTION.object_offset as u64))
}

/// Guards that the record at `record` has the receiver shape the entry at `entry` stores, as a
/// read (`READ`) or a store compares it (`shape_matches`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn receiver_matches<S: ArenaStage, const READ: bool>(
    stage: &mut S,
    record: S::Word,
    entry: S::Word,
    miss: S::Miss,
) -> Option<Shaped<S::Word>> {
    shape_matches::<S, READ>(
        stage,
        record,
        entry,
        (ENTRY.receiver_offset, ENTRY.receiver_complement),
        miss,
    )
}

/// Whether the entry at `entry` is an own entry: its holder word is the stored own holder.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn entry_slot<S: Stage>(stage: &mut S, entry: S::Word) -> S::Word {
    let slot = stage.load_u32(Region::HeapMeta.mutable(), entry, ENTRY.slot_offset as i32);
    stage.and_imm(slot, u64::from(u16::MAX))
}

/// The value an own entry at `entry` (an address) names in the object record at `record`:
/// `None` (leaving at `miss`) where the record's exact shape is not the entry's. A record whose
/// extras displaced its values (an intrinsic such as `Math`, a prototype) answers from them
/// (`holder_value`). The entry stores each of its words complemented against the empty entry, so
/// a shape equal to the record's shape complemented is the guard.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| plain_slot(stage, record, payload, slot, miss),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| holder_value(stage, record, slot, miss),
    )
}

/// The value a prototype-held entry at `entry` names for the object record at `record`
/// (`Vm::ordinary_holder_entry_value`): the receiver's shape is the entry's, its prototype link
/// names an object record of the entry's holder shape, and the value is the holder's at the
/// entry's slot. `None` (leaving at `miss`) for any other receiver, link or holder, so a changed
/// prototype is a miss.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn holder_entry_value<S: ArenaStage>(
    stage: &mut S,
    shaped: Shaped<S::Word>,
    entry: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let link = crate::staged::object::proto_link(stage, shaped.record());
    let id = crate::staged::object::proto_object_record_id(stage, link, miss)?;
    let holder = crate::staged::object::object_record_at(stage, id);
    let holder = shape_matches::<S, true>(
        stage,
        holder,
        entry,
        (ENTRY.holder_offset, ENTRY.holder_complement),
        miss,
    )?;
    let slot = entry_slot(stage, entry);
    holder_value(stage, holder.record(), slot, miss)
}
