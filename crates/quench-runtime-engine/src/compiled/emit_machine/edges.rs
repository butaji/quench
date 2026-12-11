//! The Machine primitives at a closed function's edges: addresses typed by the target's pointer,
//! the trap that ends a block no run reaches, and the call a handler protects.
use super::Raw;
use cranelift_codegen::ir::{self, InstBuilder};

impl Raw<'_> {
    /// The address of frame slot `slot`, as a `pointer`.
    pub(crate) fn pointer_slot(&mut self, pointer: ir::Type, slot: ir::StackSlot) -> ir::Value {
        self.ins().stack_addr(pointer, slot, 0)
    }

    /// The address of data symbol `symbol`, as a `pointer`.
    pub(crate) fn pointer_symbol(
        &mut self,
        pointer: ir::Type,
        symbol: ir::GlobalValue,
    ) -> ir::Value {
        self.ins().symbol_value(pointer, symbol)
    }

    /// Ends the block: no run reaches it (after a call that never returns).
    pub(crate) fn unreachable(&mut self) {
        let code = ir::TrapCode::user(1).unwrap_or(ir::TrapCode::STACK_OVERFLOW);
        self.ins().trap(code);
    }

    /// Calls `callee` under the exception table `table`, which names the normal and landing blocks.
    pub(crate) fn protected_call(
        &mut self,
        callee: ir::FuncRef,
        arguments: &[ir::Value],
        table: ir::ExceptionTable,
    ) {
        self.ins().try_call(callee, arguments, table);
    }
}
