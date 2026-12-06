//! The values a dispatch's arms join (`union_emit`): what each function returns, the block the arms meet at,
//! and each arm's direct call.
use super::*;

impl Emitter<'_, '_> {
    /// What `function` returns.
    pub(in crate::aot::residual) fn returns_of(&self, function: u32) -> Val {
        self.module.analysis.functions[function as usize]
            .as_ref()
            .map_or(Val::Unset, |known| known.returns.clone())
    }

    /// The block a dispatch's arms join at, with a parameter for the word `returns` holds its value in.
    pub(in crate::aot::residual) fn merge(&mut self, returns: &Val) -> ir::Block {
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
    pub(in crate::aot::residual) fn merged(&mut self, merge: ir::Block, returns: &Val) -> Held {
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
    pub(in crate::aot::residual) fn join_arm(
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
    pub(in crate::aot::residual) fn arm(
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
