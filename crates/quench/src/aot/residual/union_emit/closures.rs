//! Calls of a closure set (`union_emit`): the tag of the set's word picks the closure called, and each closure
//! is called with its record where it is bound.
use super::*;

impl Emitter<'_, '_> {
    /// A call of the closure set the callee register holds: one direct call per function, picked by the tag of
    /// the set's word (`Val::Closures`), each with its record, the word's address, where its maker keeps one.
    pub(in crate::aot::residual) fn call_closures(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
        functions: &[u32],
    ) -> Result<Held, String> {
        let callee = instruction.register_b();
        let kind = kinds::register(state, callee)?;
        let Held::Pointer(word) = self.read(usize::from(callee), &kind) else {
            return Err("a closure set in no word".into());
        };
        let this = self.set_receiver(state, instruction.register_c())?;
        let returns = functions.iter().fold(Val::Unset, |kind, function| {
            kind.join(&self.returns_of(*function))
        });
        let (tag, record) = self.decoded(word, functions)?;
        let merge = self.merge(&returns);
        let (last, tested) = functions
            .split_last()
            .ok_or("a closure set of no function")?;
        let arms = self.closure_arms(tested)?;
        let last_arm = self.b.create_block();
        code::dispatch(self.b, tag, &arms, last_arm);
        let window = instruction.call_window();
        let targets = tested
            .iter()
            .zip(arms.iter().map(|(_, arm)| *arm))
            .chain([(last, last_arm)]);
        self.closure_calls(state, targets, (record, this, window), (&returns, merge))?;
        Ok(self.merged(merge, &returns))
    }

    /// The object word a closure set's call takes as `this`: the receiver register's, where its kind is a pointer.
    fn set_receiver(&mut self, state: &[Val], receiver: u16) -> Result<Option<ir::Value>, String> {
        Ok(match kinds::register(state, receiver)? {
            kind if kind.is_pointer() => match self.read(usize::from(receiver), &kind) {
                Held::Pointer(value) => Some(value),
                _ => None,
            },
            _ => None,
        })
    }

    /// Calls each function of a closure set in the arm the dispatch gave it (`targets`), with the set's record where the
    /// function is bound; each arm's value joins the others at `merge`.
    fn closure_calls<'t>(
        &mut self,
        state: &[Val],
        targets: impl Iterator<Item = (&'t u32, ir::Block)>,
        (record, this, window): (ir::Value, Option<ir::Value>, RegisterWindow),
        (returns, merge): (&Val, ir::Block),
    ) -> Result<(), String> {
        for (function, arm) in targets {
            self.b.switch_to_block(arm);
            let environment = self
                .module
                .analysis
                .facts
                .bound(*function)
                .then_some(record);
            let held = self.call_function(state, *function, environment, this, window)?;
            self.join_arm(held, &self.returns_of(*function), returns, merge)?;
        }
        Ok(())
    }

    /// The tag and the record of a closure set's `word` of `functions`: a set past the tag bits holds no record (its
    /// members are unbound), so its word is the tag.
    pub(in crate::aot::residual) fn decoded(
        &mut self,
        word: ir::Value,
        functions: &[u32],
    ) -> Result<(ir::Value, ir::Value), String> {
        if self.module.analysis.whole_words(functions)? {
            return Ok((word, word));
        }
        Ok(code::untagged(self.b, word))
    }

    /// One dispatch arm per function but the last: its tag, and the block the arm runs in.
    pub(in crate::aot::residual) fn closure_arms(&mut self, tested: &[u32]) -> Result<Vec<(u32, ir::Block)>, String> {
        let mut arms = Vec::new();
        for function in tested {
            let tag = self.module.analysis.closure_tag(*function)?;
            arms.push((
                u32::try_from(tag).unwrap_or_default(),
                self.b.create_block(),
            ));
        }
        Ok(arms)
    }
}
