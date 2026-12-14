use super::*;

impl Emitter<'_> {
    /// Lays out a parameter copy of `instruction` (a `Move` unfolding emits): the staged move row of the
    /// numeric decode, live with the copies so far.
    pub(super) fn push_copy(
        &mut self,
        instruction: &WideInstruction,
        copied: &mut Vec<Register>,
    ) -> Result<(), Refused> {
        let decoded = numeric_row(self.callee.numbers, *instruction)
            .flatten()
            .ok_or(Refused::Unfold(unfold::Refused::Arguments))?;
        self.rows.push(SiteRow {
            decoded,
            pc: None,
            live: copied.clone(),
        });
        copied.push(instruction.result_register());
        Ok(())
    }
}
