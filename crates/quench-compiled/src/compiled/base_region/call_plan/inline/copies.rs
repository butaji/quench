use super::*;

impl Emitter<'_> {
    /// Lays out a parameter copy of `instruction`: a move of its source into its result, live with the copies so far.
    pub(super) fn push_copy(&mut self, instruction: &WideInstruction, copied: &mut Vec<Register>) {
        let decoded = Decoded::number(
            Kind::Move,
            Some(instruction.result_register()),
            Some(Source::Register(instruction.register_b())),
            None,
            None,
        );
        self.rows.push(SiteRow {
            decoded,
            pc: None,
            live: copied.clone(),
        });
        copied.push(instruction.result_register());
    }
}
