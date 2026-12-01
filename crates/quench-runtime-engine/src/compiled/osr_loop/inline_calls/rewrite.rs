use super::*;

impl<'a, 'r> InlineScan<'a, 'r> {
    /// Moves the field read at `own` to the fresh register `fresh` (`rewritten`), and the callee's path reads
    /// through the receiver's path `receiver_path`.
    pub(super) fn rewrite_receiver_read(
        &mut self,
        fresh: Register,
        own: usize,
        receiver_path: FieldPath,
        callee_path: &mut FieldPath,
    ) {
        let caller = self.caller;
        let header = self.header;
        self.total += 1;
        self.rewritten.insert(
            header + own as u32,
            super::super::super::meaning_compiled::field_read_record(
                fresh,
                caller[own].b(),
                caller[own].c(),
                caller[own].imm(),
            ),
        );
        callee_path.root = receiver_path.root;
        callee_path.steps.splice(0..0, receiver_path.steps);
    }
}
