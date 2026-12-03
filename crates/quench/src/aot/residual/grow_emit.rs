//! The growth check of a growing array's store in a residual function (`object_emit`): a key inside the array's
//! length word stores in place, and only a key past it calls the growth edge, which makes room for it.
use super::emit::Emitter;
use super::heap::GROWN_LENGTH;
use super::lower::Edge;
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::staged::sealed;

impl Emitter<'_, '_> {
    /// Calls `Edge::ArrayReserve` for `array` where the int32 `key` lies past its length word; an in-range key runs
    /// no call. `absent` is the hole word the growth fills in.
    pub(super) fn reserve_past_length(&mut self, array: ir::Value, key: ir::Value, absent: ir::Value) {
        let length = closed::field_read(
            self.b,
            array,
            sealed::Place::word(GROWN_LENGTH, sealed::Held::Int32),
        );
        let (_, within) = code::bounded_index(self.b, key, length);
        let (grow, settled) = (self.b.create_block(), self.b.create_block());
        code::branch(self.b, within, settled, grow);
        self.b.switch_to_block(grow);
        let key = code::sign_extended(self.b, key);
        self.edge_call(Edge::ArrayReserve, &[array, key, absent]);
        code::jump(self.b, settled, &[]);
        self.b.switch_to_block(settled);
    }
}
