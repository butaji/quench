//! The calls of a closure set in a residual function: each closure's arm, and the join of what they return.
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
        let this = self.this_word(state, instruction.register_c())?;
        let returns = self.returns_of_each(functions);
        let (tag, record) = self.decoded(word, functions)?;
        let merge = self.merge(&returns);
        let (last, tested) = functions
            .split_last()
            .ok_or("a closure set of no function")?;
        let arms = self.closure_arms(tested)?;
        let last_arm = self.b.create_block();
        code::dispatch(self.b, tag, &arms, last_arm);
        let window = instruction.call_window();
        let targets = tested.iter().zip(arms.iter().map(|(_, arm)| *arm));
        for (function, arm) in targets.chain([(last, last_arm)]) {
            self.b.switch_to_block(arm);
            let environment = self
                .module
                .analysis
                .facts
                .bound(*function)
                .then_some(record);
            let held = self.call_function(state, *function, environment, this, window)?;
            self.join_arm(held, &self.returns_of(*function), &returns, merge)?;
        }
        Ok(self.merged(merge, &returns))
    }

    /// The join of what `functions` return.
    fn returns_of_each(&self, functions: &[u32]) -> Val {
        let lattice = &self.module.analysis.facts.run.lattice;
        functions.iter().fold(Val::Unset, |kind, function| {
            kind.join(&self.returns_of(*function), lattice)
        })
    }

    /// The object word register `receiver` holds as a call's `this`, `None` where its kind is no object.
    fn this_word(&mut self, state: &[Val], receiver: u16) -> Result<Option<ir::Value>, String> {
        let kind = kinds::register(state, receiver)?;
        Ok(match kind {
            kind if kind.is_pointer() => match self.read(usize::from(receiver), &kind) {
                Held::Pointer(value) => Some(value),
                _ => None,
            },
            _ => None,
        })
    }

    /// The tag and the record of a closure set's `word` of `functions`: a set past the tag bits holds no record (its
    /// members are unbound), so its word is the tag.
    pub(super) fn decoded(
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
    pub(super) fn closure_arms(&mut self, tested: &[u32]) -> Result<Vec<(u32, ir::Block)>, String> {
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

    /// What `function` returns.
    pub(super) fn returns_of(&self, function: u32) -> Val {
        self.module.analysis.functions[function as usize]
            .as_ref()
            .map_or(Val::Unset, |known| known.returns)
    }

    /// The block a dispatch's arms join at, with a parameter for the word `returns` holds its value in.
    pub(super) fn merge(&mut self, returns: &Val) -> ir::Block {
        let param = match (returns.held_rank(), returns.is_pointer(), returns) {
            (Some(rank), ..) => Some(rank_type(rank)),
            (None, true, _) => Some(self.module.pointer),
            (None, false, Val::Boolean) => Some(types::I8),
            _ => None,
        };
        let merge = self.b.create_block();
        if let Some(ty) = param {
            self.b.append_block_param(merge, ty);
        }
        if returns.held_pair() {
            self.b.append_block_param(merge, self.module.pointer);
            self.b.append_block_param(merge, self.module.pointer);
        }
        merge
    }

    /// The value a dispatch's arms joined at `merge`, as `returns` holds it.
    pub(super) fn merged(&mut self, merge: ir::Block, returns: &Val) -> Held {
        self.b.switch_to_block(merge);
        if let [bytes, length] = self.b.block_params(merge)[..] {
            return Held::Bytes(bytes, length);
        }
        let value = self.b.block_params(merge).first().copied();
        match (value, returns.held_rank()) {
            (Some(value), Some(rank)) => Held::Number(value, rank),
            (Some(value), None) if returns.is_pointer() => Held::Pointer(value),
            (Some(value), None) => Held::Boolean(value),
            (None, _) => Held::Known,
        }
    }

    /// Goes on to `merge` with an arm's value `held`, of kind `kind`, as `returns` holds it.
    pub(super) fn join_arm(
        &mut self,
        held: Held,
        kind: &Val,
        returns: &Val,
        merge: ir::Block,
    ) -> Result<(), String> {
        let held = self.conform(held, kind, returns)?;
        let value = match (held, returns.held_rank()) {
            (Held::Number(value, from), Some(rank)) => Some(self.widen(value, from, rank)),
            (Held::Pointer(value) | Held::Boolean(value), None) => Some(value),
            (Held::Bytes(bytes, length), None) => {
                code::jump(self.b, merge, &[bytes, length]);
                return Ok(());
            }
            (Held::Known, None) => None,
            _ => return Err("a dispatch's functions that return unlike values".into()),
        };
        code::jump(self.b, merge, &value.into_iter().collect::<Vec<_>>());
        Ok(())
    }

    /// One class's arm of a dispatch: the direct call of `function`, its value as `returns` holds it, then on to `merge`.
    pub(super) fn arm(
        &mut self,
        state: &[Val],
        function: u32,
        object: ir::Value,
        window: RegisterWindow,
        returns: &Val,
        merge: ir::Block,
    ) -> Result<(), String> {
        let held = self.call_function(state, function, None, Some(object), window)?;
        let kind = self.returns_of(function);
        self.join_arm(held, &kind, returns, merge)
    }
}
