//! A function's code once its nested reads split and its closures' unfoldings splice in (`body_of`, `relocate`): the
//! instructions and their program sites, with every jump target moved to where its instruction now starts.

use super::ProgramPc;
use quench_runtime::bytecode::{
    FieldBase, FieldLookup, FieldSite, ImmediateRole, ResidualProgram, WideInstruction,
};

/// Each nested named read of `code` (`this.a.b`, one instruction over a `FieldSite`) as its two named reads, the
/// second from the register the first writes; `None` where `code` has none. A nested site is a fusion of the
/// interpreter's dispatch; the analysis reads each step's object, so it takes the steps the fusion stands for.
fn nested_reads(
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

/// The instructions and sites of program function `index`: its nested reads split (`nested_reads`), then threaded.
pub(super) fn body_of(
    program: &ResidualProgram,
    field_sites: &[FieldSite],
    index: u32,
) -> (Vec<WideInstruction>, Vec<ProgramPc>) {
    let code: Vec<WideInstruction> = program.function(index as usize).instructions().collect();
    let sites: Vec<ProgramPc> = (0..code.len()).map(|pc| (index, pc as u32)).collect();
    let (code, sites) = match nested_reads(&code, field_sites) {
        Some(split) => relocate(&code, &sites, &nested_pieces(index, split)),
        None => (code, sites),
    };
    crate::aot::residual::threading::threaded(code, sites)
}

/// The pieces of each nested read `split` names (`nested_reads`) of the function `index`'s code, each piece at the
/// read's own site.
fn nested_pieces(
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

/// Where each instruction of a code starts once `unfolded` is spliced in (its length, where it is one), then the
/// length of the whole.
pub(in crate::aot::residual) fn starts_of(
    unfolded: &[Option<(Vec<WideInstruction>, Vec<ProgramPc>)>],
) -> Vec<u32> {
    let mut starts = Vec::with_capacity(unfolded.len() + 1);
    let mut at = 0u32;
    for at_pc in unfolded {
        starts.push(at);
        at += at_pc.as_ref().map_or(1, |(done, _)| done.len() as u32);
    }
    starts.push(at);
    starts
}

/// `instruction` with its jump target (its immediate, where it is a jump) moved by `target`.
pub(in crate::aot::residual) fn retargeted(
    instruction: WideInstruction,
    target: &dyn Fn(u32) -> u32,
) -> WideInstruction {
    match instruction.op().immediate_role() {
        ImmediateRole::JumpTarget => WideInstruction::new(
            instruction.op(),
            instruction.a(),
            instruction.b(),
            instruction.c(),
            target(instruction.imm()),
        ),
        _ => instruction,
    }
}

/// `code` with each instruction `unfolded` names replaced by its unfolding, every jump target moved to where its
/// instruction now starts (an unfolding's local targets by where it starts).
pub(in crate::aot::residual) fn relocate(
    code: &[WideInstruction],
    sites: &[ProgramPc],
    unfolded: &[Option<(Vec<WideInstruction>, Vec<ProgramPc>)>],
) -> (Vec<WideInstruction>, Vec<ProgramPc>) {
    let starts = starts_of(unfolded);
    let length = starts[code.len()] as usize;
    let mut out = Vec::with_capacity(length);
    let mut out_sites = Vec::with_capacity(length);
    for (pc, instruction) in code.iter().enumerate() {
        match &unfolded[pc] {
            Some((done, done_sites)) => {
                out.extend(
                    done.iter()
                        .map(|inner| retargeted(*inner, &|local| starts[pc] + local)),
                );
                out_sites.extend_from_slice(done_sites);
            }
            None => {
                out.push(retargeted(*instruction, &|target| starts[target as usize]));
                out_sites.push(sites[pc]);
            }
        }
    }
    (out, out_sites)
}
