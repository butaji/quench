//! One fold projects the finished records into ordered hint sites and function-wide facts.
use super::*;
use quench_runtime::bytecode::{FieldLookup, FieldSite, Traits};

/// A missing site cannot rule out a read through `this`. Keep the conservative
/// operand test even on instructions whose fields can hold other encodings.
fn reads_this(instruction: WideInstruction, sites: &[FieldSite]) -> bool {
    let through_this = |index: usize| {
        sites
            .get(index)
            .is_none_or(|site| site.base == FieldBase::THIS)
    };
    instruction.op().traits().has(Traits::THIS_RECEIVER)
        || instruction.op().immediate_role() == ImmediateRole::FieldLookup
            && match instruction.field_lookup() {
                Some(FieldLookup::Atom { base, .. }) => base == FieldBase::THIS,
                Some(FieldLookup::Site(index)) => through_this(index),
                None => false,
            }
        || [instruction.a(), instruction.b(), instruction.c()]
            .into_iter()
            .any(|word| {
                Operand(word)
                    .field_index()
                    .is_some_and(|index| through_this(usize::from(index)))
            })
}

#[derive(Default)]
pub(super) struct ViewFacts {
    pub(super) fields: Vec<u32>,
    pub(super) names: Vec<u32>,
    pub(super) backward_jumps: usize,
    pub(super) feedback: bool,
    pub(super) this_rows: bool,
}

impl ViewFacts {
    pub(super) fn project(
        decoded: &[WideInstruction],
        sites: &[FieldSite],
        loops: &[LoopSite],
    ) -> Self {
        let mut facts = Self::default();
        let collect_feedback =
            quench_runtime::jit_mode::tiers_allowed(quench_runtime::jit_mode::Tier::ANY);
        for (pc, &instruction) in decoded.iter().enumerate() {
            let op = instruction.op();
            facts.feedback = facts.feedback || (collect_feedback && has_operand_feedback(op));
            facts.this_rows = facts.this_rows || reads_this(instruction, sites);
            if quench_runtime::staged::jumps(op) && instruction.jump_target() <= pc as u32 {
                facts.backward_jumps += 1;
            }
            // A hookable header owns the operand that would hold the hint.
            if holds_field_hint(op)
                && !loops
                    .iter()
                    .any(|site| site.hookable && site.header as usize == pc)
            {
                let hints = if is_global_name_access(op) {
                    &mut facts.names
                } else {
                    &mut facts.fields
                };
                hints.push(pc as u32);
            }
        }
        facts
    }
}

/// The loops' backedges, each with the first loop closing there, sorted by backedge.
pub(super) fn loop_backedge_index(loops: &[LoopSite]) -> Box<[(u32, u32)]> {
    let mut loop_at_backedge: Vec<(u32, u32)> = loops
        .iter()
        .enumerate()
        .map(|(index, site)| (site.backedge, index as u32))
        .collect();
    loop_at_backedge.sort_unstable();
    loop_at_backedge.dedup_by_key(|&mut (backedge, _)| backedge);
    loop_at_backedge.into_boxed_slice()
}

#[cfg(test)]
#[test]
fn view_facts_preserve_catalog_sites_in_pc_order() {
    let decoded: Vec<_> = (0..Op::COUNT)
        .filter_map(Op::from_index)
        .map(|op| WideInstruction::new(op, 0, 0, 0, 0))
        .collect();
    for body in [decoded.as_slice(), &[]] {
        let facts = ViewFacts::project(body, &[], &[]);
        let hints = |names| {
            body.iter().enumerate().filter_map(move |(pc, row)| {
                let op = row.op();
                (holds_field_hint(op) && is_global_name_access(op) == names).then_some(pc as u32)
            })
        };
        assert!(facts.fields.into_iter().eq(hints(false)));
        assert!(facts.names.into_iter().eq(hints(true)));
        assert_eq!(
            facts.feedback,
            body.iter().any(|r| has_operand_feedback(r.op()))
        );
        assert_eq!(
            facts.backward_jumps,
            body.iter()
                .filter(|r| quench_runtime::staged::jumps(r.op()))
                .count()
        );
    }
}
