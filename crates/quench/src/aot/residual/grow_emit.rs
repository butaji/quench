//! The growth check of a growing array's store in a residual function (`object_emit`): a key inside the array's
//! length word stores in place, and only a key past it calls the growth edge, which makes room for it. The growth edge
//! moves the array's header, so the grow path reloads the header variables `array_cache` keeps for the register.
use super::emit::Emitter;
use super::lower::Edge;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::Register;

impl Emitter<'_, '_> {
    /// Calls `Edge::ArrayReserve` for the array `register` holds (`array`) where the int32 `key` lies past its length
    /// word; an in-range key runs no call. `absent` is the hole word the growth fills in.
    pub(super) fn reserve_past_length(
        &mut self,
        register: Register,
        array: ir::Value,
        key: ir::Value,
        absent: ir::Value,
    ) {
        let length = self.header_length(register, array);
        let (_, within) = code::bounded_index(self.b, key, length);
        let (grow, settled) = (self.b.create_block(), self.b.create_block());
        code::branch(self.b, within, settled, grow);
        self.b.switch_to_block(grow);
        let key = code::sign_extended(self.b, key);
        self.edge_call(Edge::ArrayReserve, &[array, key, absent]);
        self.reload_header(register, array);
        code::jump(self.b, settled, &[]);
        self.b.switch_to_block(settled);
    }
}
