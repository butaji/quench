//! `substring` of a run-time string: the units between the bounds, cut into the support's text by the substring edge
//! (`string_slice_edges`) and ended as a string value; a string it does not serve restarts the run as the engine's
//! (`fallback`). A bound is an int32, or a Number read as the int32 it holds exactly.
use super::emit::{Emitter, Held};
use super::kinds::{self, Val, RANK_INT32, RANK_NUMBER};
use super::lower::Edge;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::RegisterWindow;

impl Emitter<'_, '_> {
    /// The int32 in `register`: an int32's own, or a Number's where it holds one exactly, else a restart.
    pub(super) fn int32_register(&mut self, state: &[Val], register: u16) -> Result<ir::Value, String> {
        let kind = kinds::register(state, register)?;
        match self.read(usize::from(register), &kind) {
            Held::Number(int32, RANK_INT32) => Ok(int32),
            Held::Number(number, RANK_NUMBER) => Ok(self.int32_or_restart(number)),
            _ => Err(format!("an int32 of {kind:?}")),
        }
    }

    /// `substring` of the run-time string in `receiver` between the bounds in the window's registers.
    pub(super) fn string_slice(
        &mut self,
        state: &[Val],
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let Held::Pointer(string) = self.read(usize::from(receiver), &Val::Str) else {
            return Err("a substring of no string value".into());
        };
        let start = self.int32_register(state, window.base)?;
        // An absent end is the string's length, which the cut clamps every larger bound to.
        let end = match window.count > 1 {
            true => self.int32_register(state, window.base + 1)?,
            false => code::constant(self.b, ir::types::I32, i64::from(i32::MAX)),
        };
        let served = self.edge_call(Edge::TextSubstring, &[string, start, end])[0];
        self.restart_unless(|b, held, restart| code::branch(b, served, held, restart));
        Ok(Held::Pointer(self.edge_call(Edge::TextString, &[])[0]))
    }
}
