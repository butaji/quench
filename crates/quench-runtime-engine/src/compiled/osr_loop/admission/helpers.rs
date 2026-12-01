use super::*;

/// The definitions of `register` that reach its receiver reads: each read's nearest local definition, else all of them.
pub(super) fn reaching_definitions(
    instructions: &[WideInstruction],
    register: Register,
    definitions: &[usize],
    block_starts: &std::collections::BTreeSet<usize>,
) -> std::collections::BTreeSet<usize> {
    let accesses = instructions
        .iter()
        .enumerate()
        .filter(|(_, instruction)| {
            quench_runtime::staged::indexes_receiver(instruction.op())
                && object_reads(**instruction) == Some(register)
        })
        .map(|(offset, _)| offset);
    let mut reaching = std::collections::BTreeSet::new();
    for access in accesses {
        let local = (0..access)
            .rev()
            .find(|at| definitions.contains(at) || block_starts.contains(at))
            .filter(|at| definitions.contains(at));
        match local {
            Some(at) => {
                reaching.insert(at);
            }
            None => reaching.extend(definitions.iter().copied()),
        }
    }
    reaching
}
