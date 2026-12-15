//! Scalar replacement after convergence. The consuming rows decide whether
//! the payload suffices. Keep the original facts until every use agrees.
use super::{Abstract, AbstractFrame, Effect, Slot, Solved, Type};
use crate::bytecode::WideInstruction;
use crate::staged::abstract_frame::Snapshot;
use crate::staged::program_set::ProgramSet;

impl AbstractFrame {
    pub(in crate::staged) fn time_copy(&mut self, stage: &Abstract, slot: Slot) {
        if slot.ty == Type::language(crate::ValueType::Object) && stage.dates(slot) {
            self.effect = Some(Effect::TimeValue);
        }
    }
}

#[cold]
pub(super) fn time_values(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    solved: &mut [Option<Solved>],
) {
    if !stage.has_date_sites() {
        return;
    }
    for body in solved.iter().flatten() {
        let code = set.record(body.source).instructions();
        for (instruction, before) in code.zip(&body.before) {
            if let Some(row) = before
                && !admits(stage, instruction, row)
            {
                return;
            }
        }
    }
    for body in solved.iter_mut().flatten() {
        for row in body.before.iter_mut().flatten() {
            replace_row(stage, row);
            if let Some(after) = row.returned.as_deref_mut() {
                replace_row(stage, after);
            }
        }
        replace(stage, &mut body.returned);
    }
}

#[cold]
fn replace_row(stage: &Abstract, row: &mut Snapshot) {
    if matches!(row.effect, Some(Effect::TimeRecord(_))) {
        row.effect = Some(Effect::Clock);
    }
    for at in 0..row.slots.len() {
        if stage.dates(row.slots[at]) {
            row.slots[at] = Slot::of_type(Type::NUMBER);
        }
    }
    replace(stage, &mut row.this);
}

fn replace(stage: &Abstract, slot: &mut Slot) {
    if stage.dates(*slot) {
        *slot = Slot::of_type(Type::NUMBER);
    }
}

/// Even a join that lost the precise identity can still observe the record.
/// Recheck escape after convergence, including later writes through aliases.
#[cold]
fn admits(stage: &Abstract, instruction: WideInstruction, row: &Snapshot) -> bool {
    if let Some(Effect::TimeRecord(record)) = row.effect
        && !stage.dates(record)
    {
        return false;
    }
    let (instruction, _) = instruction.split_return();
    let reads = crate::bytecode::unfold::read_registers(instruction).unwrap_or_else(|named| named);
    reads.iter().all(|&register| {
        let Some(&slot) = row.slots.get(usize::from(register)) else {
            return false;
        };
        let time = stage.reachable_sites(slot.value).iter().any(|&site| {
            stage
                .objects
                .definite
                .contains(&(site, crate::staged::abstract_objects::TIME_VALUE))
        });
        !time || (matches!(row.effect, Some(Effect::TimeValue)) && stage.dates(slot))
    })
}

/// Argument evaluation has already run. The primary result is the only
/// remaining use once every observation of the extra channel folded.
#[cold]
pub(super) fn return_windows(solved: &mut [Option<Solved>]) {
    for body in solved.iter_mut().flatten() {
        for row in body.before.iter_mut().flatten() {
            if let Some(Effect::ReturnWindow { primary, .. }) = row.effect {
                row.effect = Some(Effect::Alias(primary));
            }
        }
    }
}
