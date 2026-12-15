//! What a body's completing rows prove of the value it returns (`LaneMethod::returns`), and what a call's destination
//! takes of its callees' bodies (`Decoded::returns`).

use super::*;
use quench_rows::call_facts::ReturnFact;

/// The meet over the reached completing rows of what the proofs hold of their returned value (`returned`), from the `before`
/// of the fixpoint: a row the fixpoint never reaches holds nothing.
pub(super) fn fact(rows: &[Decoded], reached: &Bits, before: &[Option<Proved>]) -> ReturnFact {
    ReturnFact::meet_all(
        (0..rows.len())
            .filter(|&k| reached.contains(k) && completes(&rows[k]))
            .map(|k| {
                before[k].as_ref().map_or(ReturnFact::UNKNOWN, |held| returned(&rows[k], held))
            }),
    )
}

/// Whether `row` completes the activation with a value (`Decoded::completes`, a body's `Return`).
fn completes(row: &Decoded) -> bool {
    row.completes || row.step == Some(Step::Return)
}

/// The fact a completing `row`, reached with `held`, returns: the proofs hold of the returned register after it.
fn returned(row: &Decoded, held: &Proved) -> ReturnFact {
    let out = after(row, held);
    match returned_register(row) {
        Some(register) if out.holds(register) => ReturnFact {
            object: true,
            layout: out.layout(register).and_then(LayoutSet::single),
        },
        _ => ReturnFact::UNKNOWN,
    }
}

/// The register a completing row returns: the one a `Return` reads, else the result its instruction writes.
fn returned_register(row: &Decoded) -> Option<Register> {
    match row.step {
        Some(Step::Return) => row.a.and_then(register_of),
        _ => row.dst,
    }
}

/// The destination of a call row is the value its callees return (`Decoded::returns`): a direct object, of the layout the
/// callees' bodies name, as a typed object read's destination is (`typed_object`).
pub(super) fn called(proved: &mut Proved, row: &Decoded) {
    let Some(dst) = row.dst.filter(|_| matches!(row.step, Some(Step::Call(_)))) else {
        return;
    };
    if !row.returns.object {
        return;
    }
    proved_object(proved, dst);
    if let Some(layout) = row.returns.layout {
        proved.layouts.push((dst, LayoutSet::one(layout)));
    }
}
