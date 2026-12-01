//! The trace of an image body's planned steps (`report_steps`): diagnostics only.

use super::*;

/// Prints each record of an image body whose rows call a general step helper (`Step`, `VmStep`), with its
/// opcode and step kind: what an image needs the interpreter's semantics for (the aot-lanes trace).
pub(super) fn report_steps(layout: &Layout, program: &ResidualProgram, singles: &[Planned]) {
    let code: Vec<_> = program
        .function(layout.id as usize)
        .instructions()
        .collect();
    for (k, helper) in singles
        .iter()
        .enumerate()
        .filter_map(|(k, row)| steps(row).map(|helper| (k, helper)))
    {
        match layout.origins.get(k) {
            Some(crate::compiled::lane_unit::Origin::Caller(pc)) => {
                let name = code.get(*pc as usize).map_or("?", |instruction| {
                    quench_runtime::bytecode::Op::NAMES[instruction.op() as usize]
                });
                eprintln!(
                    "aot-lanes: step record {} pc {pc} {name} {helper}",
                    layout.id
                );
            }
            _ => eprintln!(
                "aot-lanes: step record {} row {k} inlined {helper}",
                layout.id
            ),
        }
    }
}
