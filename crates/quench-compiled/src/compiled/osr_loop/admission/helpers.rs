use super::*;
use quench_runtime::bitset::BitSet;

/// The definitions of `register` that reach its receiver reads: each read's nearest local definition, else all of them.
pub(super) fn reaching_definitions(
    instructions: &[WideInstruction],
    register: Register,
    definitions: &[usize],
    block_starts: &BitSet,
) -> BitSet {
    let accesses = instructions
        .iter()
        .enumerate()
        .filter(|(_, instruction)| {
            quench_runtime::staged::indexes_receiver(instruction.op())
                && object_reads(**instruction) == Some(register)
        })
        .map(|(offset, _)| offset);
    let mut reaching = BitSet::new(instructions.len());
    for access in accesses {
        let local = (0..access)
            .rev()
            .find(|at| definitions.contains(at) || block_starts.contains(*at))
            .filter(|at| definitions.contains(at));
        match local {
            Some(at) => {
                reaching.insert(at);
            }
            None => {
                for definition in definitions {
                    reaching.insert(*definition);
                }
            }
        }
    }
    reaching
}
