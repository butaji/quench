//! The nested named reads of a code: one instruction over a two-step `FieldSite` is split into the two named reads
//! it fuses (`nested_reads`), and each split read's pieces are placed at its own site (`nested_pieces`).
use super::*;
use quench_runtime::bytecode::{FieldBase, FieldLookup};

/// Each nested named read of `code` (`this.a.b`, one instruction over a `FieldSite`) as its two named reads, the
/// second from the register the first writes; `None` where `code` has none. A nested site is a fusion of the
/// interpreter's dispatch; the analysis reads each step's object, so it takes the steps the fusion stands for.
pub(super) fn nested_reads(
    code: &[WideInstruction],
    sites: &[FieldSite],
) -> Option<Vec<Option<Vec<WideInstruction>>>> {
    let split: Vec<Option<Vec<WideInstruction>>> = code
        .iter()
        .map(|instruction| {
            if !quench_runtime::staged::reads_named_field(instruction.op()) {
                return None;
            }
            let Some(FieldLookup::Site(index)) = instruction.field_lookup() else {
                return None;
            };
            let site = sites.get(index)?;
            let ((first, first_cache), Some((second, second_cache)), None) =
                (site.first, site.second, site.sink)
            else {
                return None;
            };
            let target = instruction.result_register();
            Some(vec![
                WideInstruction::new(instruction.op(), target, site.base.0, first_cache, first),
                WideInstruction::new(
                    instruction.op(),
                    instruction.a(),
                    FieldBase::register(target).0,
                    second_cache,
                    second,
                ),
            ])
        })
        .collect();
    split.iter().any(Option::is_some).then_some(split)
}

/// The pieces of each nested read `split` names (`nested_reads`) of the function `index`'s code, each piece at the
/// read's own site.
pub(super) fn nested_pieces(
    index: u32,
    split: Vec<Option<Vec<WideInstruction>>>,
) -> Vec<Option<(Vec<WideInstruction>, Vec<ProgramPc>)>> {
    split
        .into_iter()
        .enumerate()
        .map(|(pc, pieces)| {
            pieces.map(|pieces| {
                let sites = vec![(index, pc as u32); pieces.len()];
                (pieces, sites)
            })
        })
        .collect()
}
