//! Where each instruction of a relocated code starts, and the code with its unfolded instructions and jump targets
//! moved to those starts (`relocate`).
use super::*;

/// Where each instruction of a code starts once `unfolded` is spliced in (its length, where it is one), then the
/// length of the whole.
fn starts_of(unfolded: &[Option<(Vec<WideInstruction>, Vec<ProgramPc>)>]) -> Vec<u32> {
    let mut starts = Vec::with_capacity(unfolded.len() + 1);
    let mut at = 0u32;
    for at_pc in unfolded {
        starts.push(at);
        at += at_pc.as_ref().map_or(1, |(done, _)| done.len() as u32);
    }
    starts.push(at);
    starts
}

/// `code` with each instruction `unfolded` names replaced by its unfolding, every jump target moved to where its
/// instruction now starts (an unfolding's local targets by where it starts).
pub(super) fn relocate(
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
