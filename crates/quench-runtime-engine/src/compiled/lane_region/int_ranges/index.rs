use super::*;

impl Lowering<'_, '_> {
    /// The index range `instruction` at `pc` proves (`index_range`), and whether its access is hoistable.
    pub(super) fn prove_index_range(
        &self,
        (proved, seen): (&mut IntRanges, &mut Seen),
        signless: &[usize],
        (pc, instruction): (usize, WideInstruction),
        point: &Point,
    ) {
        let range = point.index_range(
            &self.inputs.program.constants,
            instruction,
            signless.binary_search(&pc).is_ok(),
        );
        if let Some(range) = range {
            proved.index_ranges.push((pc, range));
            if self.hoistable(pc, instruction, point) {
                seen.hoistable.push(pc);
            }
        }
    }
}
