//! The function's arguments: the saved parameters read by index, and forwarded calls of `apply`.
use super::super::kinds::Val;
use super::super::lower::Key;
use super::{Emitter, Held};
use quench_runtime::bytecode::RegisterWindow;

impl<'a, 'f> Emitter<'a, 'f> {
    /// `f.apply(t, arguments)` (`ops::forwarding_call`): `f`'s call with `t`, the window's first register, as `this`
    /// and the function's own arguments, its saved parameters at its count.
    pub(super) fn forwarded(
        &mut self,
        pc: usize,
        state: &[Val],
        function: u32,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let function = self.module.analysis.bodies.callee(self.index, pc, function);
        let Some(count) = self
            .kinds
            .forwarded_count(&self.module.analysis.bodies, function)
        else {
            return Err("a forwarding call of a function no single count reaches".into());
        };
        let this = self.receiver_word(state, window.base);
        self.call_passing(
            state,
            function,
            (None, this),
            super::super::call_emit::Passed::Forwarded(count),
        )
    }

    /// The saved parameter at positional argument `slot`, as its held value.
    pub(in crate::aot::residual) fn argument_held(&mut self, slot: usize) -> Result<Held, String> {
        let kind = self
            .kinds
            .params
            .get(slot)
            .ok_or("an argument past the parameters")?;
        // A text constant is known to its kind, as a text load is (`operand`'s `Held::Known`).
        if matches!(kind, Val::Text(_)) {
            return Ok(Held::Known);
        }
        if kind.held_pair() && kind.held_rank().is_none() && !kind.is_pointer() {
            let bytes = self.vars.get(self.b, Key::ArgumentBytes(slot));
            let length = self.vars.get(self.b, Key::ArgumentLength(slot));
            return Ok(Held::Bytes(self.b.use_var(bytes), self.b.use_var(length)));
        }
        let (key, rank) = match (kind.held_rank(), kind.is_pointer()) {
            (Some(rank), _) => (Key::Argument(slot, rank), Some(rank)),
            (None, true) => (
                Key::Argument(slot, super::super::lower::POINTER_ELEMENT),
                None,
            ),
            _ => return Err("an argument of no word".into()),
        };
        let var = self.vars.get(self.b, key);
        let value = self.b.use_var(var);
        Ok(match rank {
            Some(rank) => Held::Number(value, rank),
            None => Held::Pointer(value),
        })
    }
}
