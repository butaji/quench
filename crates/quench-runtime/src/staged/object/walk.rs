//! Prototype-chain walks and `instanceof` as staged words: the links a record's prototype chain
//! holds, followed by the words alone.

use super::*;
use crate::staged::{ArenaStage};
use super::{family_base, ObjectRecords};

/// The record's encoded prototype link (`Object::proto_link`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn proto_link<S: ArenaStage>(stage: &mut S, record: S::Word) -> S::Word {
    let meta = header_u32(
        stage,
        Region::ShapeWord.mutable(),
        record,
        OBJECT.meta_offset,
    );
    stage.and_imm(meta, u64::from(OBJECT.proto_mask))
}

/// The span of the object record range of prototype links. The range starts at a multiple of its
/// power-of-two span, so a link in it is the base in its high bits, one mask and compare, and
/// holds the id in its low bits, a mask that addresses the record without the subtracted base.
const RECORD_LINKS: u32 = OBJECT.proto_record_end - OBJECT.proto_record_base;
const _: () = assert!(
    RECORD_LINKS.is_power_of_two() && OBJECT.proto_record_base.is_multiple_of(RECORD_LINKS)
);

/// The link of a `null` prototype: the all-ones link field (`ProtoLink::NULL`).
const NULL_LINK: u32 = OBJECT.proto_mask;

/// Whether `link` names an object record (`ProtoLink::object_record_id`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn proto_names_record<S: Stage>(stage: &mut S, link: S::Word) -> S::Cond {
    let high = stage.and_imm(link, !u64::from(RECORD_LINKS - 1));
    stage.eq_imm(high, u64::from(OBJECT.proto_record_base))
}

/// The id of the object record `link` names, which `proto_names_record` proved it names.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn proto_record_id<S: Stage>(stage: &mut S, link: S::Word) -> S::Word {
    stage.and_imm(link, u64::from(RECORD_LINKS - 1))
}

/// The id of the object record `link` names, or `miss` where it names none.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn proto_object_record_id<S: Stage>(
    stage: &mut S,
    link: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let inside = proto_names_record(stage, link);
    stage.guard(inside, miss)?;
    Some(proto_record_id(stage, link))
}

/// A prototype walk's answer as a word: the target is not on the chain, is on it, or a link names
/// no object record (a proxy, an array, a function) or the links ran out, which only the VM decides.
pub(super) const WALK_FAILS: u64 = 0;
pub(super) const WALK_HOLDS: u64 = 1;
pub(super) const WALK_UNDECIDED: u64 = 2;

/// Whether `target`, an encoded prototype link (`ProtoLink::bits`), lies on the prototype chain of
/// the object record `object`, as `(decided, holds)`.
/// At most `links` links past the first are followed, each a nested conditional, so a stage that
/// knows its conditions runs the one arm taken and a specializer emits one block per link.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn walk_prototypes<S: ArenaStage>(
    stage: &mut S,
    object: S::Word,
    target: S::Word,
    links: u32,
) -> (S::Cond, S::Cond) {
    let answer = walk_from(stage, object, target, links);
    let undecided = stage.eq_imm(answer, WALK_UNDECIDED);
    let decided = stage.not(undecided);
    (decided, stage.eq_imm(answer, WALK_HOLDS))
}

/// The answer of the walk from `record`, with `links` more links to follow.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn walk_from<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    target: S::Word,
    links: u32,
) -> S::Word {
    let link = proto_link(stage, record);
    let (reached, null) = link_decision(stage, link, target);
    stage.choose(
        reached,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(WALK_HOLDS),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            stage.choose(
                null,
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| stage.constant(WALK_FAILS),
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| walk_on(stage, link, target, links),
            )
        },
    )
}

/// The one decision a walk makes at each link, both forms' (`walk_from`, `walk_prototypes_loop`): whether
/// `link` is the target (the walk holds) and whether it is `null` (it fails); a link that is neither goes
/// on into the record it names where it names one (`next_record`), else the walk is undecided.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn link_decision<S: Stage>(stage: &mut S, link: S::Word, target: S::Word) -> (S::Cond, S::Cond) {
    let gap = stage.sub(link, target);
    let reached = stage.eq_imm(gap, 0u64);
    (reached, stage.eq_imm(link, u64::from(NULL_LINK)))
}

/// The object record the walk goes on into past `link`, which names one (`proto_names_record`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn next_record<S: ArenaStage>(stage: &mut S, link: S::Word) -> S::Word {
    let id = proto_record_id(stage, link);
    object_record_at(stage, id)
}

/// The walk past `link`, which is neither the target nor `null`: into the object record it names.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn walk_on<S: ArenaStage>(
    stage: &mut S,
    link: S::Word,
    target: S::Word,
    links: u32,
) -> S::Word {
    let Some(rest) = links.checked_sub(1) else {
        return stage.constant(WALK_UNDECIDED);
    };
    let names = proto_names_record(stage, link);
    stage.choose(
        names,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let next = next_record(stage, link);
            walk_from(stage, next, target, rest)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(WALK_UNDECIDED),
    )
}

/// `walk_prototypes` as a loop, for a stage whose words and conditions are the machine's own
/// (the interpreter, a stencil).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn walk_prototypes_loop<S: ArenaStage<Word = u64, Cond = bool>>(
    stage: &mut S,
    object: u64,
    target: u64,
    links: u32,
) -> (bool, bool) {
    let mut record = object;
    for _ in 0..=links {
        let link = proto_link(stage, record);
        let (reached, null) = link_decision(stage, link, target);
        if reached {
            return (true, true);
        }
        if null {
            return (true, false);
        }
        if !proto_names_record(stage, link) {
            break;
        }
        record = next_record(stage, link);
    }
    (false, false)
}

/// The longest prototype chain an `instanceof` walk follows by words: an instance, its class chain and
/// `Object.prototype` end well within it, and a longer chain is the VM's to decide.
pub(crate) const INSTANCEOF_WALK_LINKS: u32 = 16;

/// Whether `value instanceof` a constructor whose `prototype` is the encoded link `target` holds, by the
/// words of `value` alone (that the constructor is steady and its `prototype` is `target` is the
/// caller's proof): a primitive, an immediate or a string, is no
/// instance, as the algorithm decides it before it reads `prototype`; a direct object's record is walked
/// (`Stage::walk_prototypes`). Any other cell (an array, a function, a proxy), a chain the walk does not
/// decide, or an absent record table leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn instanceof_by_words<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    target: S::Word,
    miss: S::Miss,
) -> Option<S::Cond> {
    let present = family_base::<S, ObjectRecords>(stage);
    let present = stage.ne_imm(present, 0u32);
    stage.guard(present, miss)?;
    let (decided, holds) = instance_decision(stage, value, target);
    stage.guard(decided, miss)?;
    Some(holds)
}

/// The walk's decision for `value` as `(decided, holds)`: whether the words decide `instanceof`, and
/// where they do, whether it holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn instance_decision<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    target: S::Word,
) -> (S::Cond, S::Cond) {
    let answer = instance_answer(stage, value, target);
    let undecided = stage.eq_imm(answer, WALK_UNDECIDED);
    (stage.not(undecided), stage.eq_imm(answer, WALK_HOLDS))
}
