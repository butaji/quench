//! `substring` of a run-time string: the units between the bounds, cut into the support's text by the substring edge
//! (`string_slice_edges`) and ended as a string value; a string it does not serve restarts the run as the engine's
//! (`fallback`). A bound is an int32, or a Number read as the int32 it holds exactly.
use super::emit::{Emitter, Held};
use super::kinds::{self, RANK_INT32, RANK_NUMBER, Val};
use super::lower::Edge;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::RegisterWindow;

impl Emitter<'_, '_> {
    /// The int32 `inline` computes where `holds` (a byte), else the int32 `edge` answers for `arguments`, in a cold
    /// block: a string's ASCII fast path and its row past ASCII (`string_slice_edges`).
    pub(super) fn inline_or_edge(
        &mut self,
        holds: ir::Value,
        inline: impl FnOnce(&mut Self) -> ir::Value,
        (edge, arguments): (Edge, &[ir::Value]),
    ) -> ir::Value {
        let (fast, slow, done) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        let joined = self.b.append_block_param(done, ir::types::I32);
        self.b.set_cold_block(slow);
        code::branch(self.b, holds, fast, slow);
        self.b.switch_to_block(fast);
        let value = inline(self);
        code::jump(self.b, done, &[value]);
        self.b.switch_to_block(slow);
        let answered = self.edge_call(edge, arguments)[0];
        code::jump(self.b, done, &[answered]);
        self.b.switch_to_block(done);
        joined
    }

    /// The int32 in `register`: an int32's own, or a Number's where it holds one exactly, else a restart.
    pub(super) fn int32_register(
        &mut self,
        state: &[Val],
        register: u16,
    ) -> Result<ir::Value, String> {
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
