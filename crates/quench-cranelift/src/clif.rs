//! The emitting state: one function being built.

use cranelift_codegen::ir;
use cranelift_frontend::FunctionBuilder;

use crate::Sink;

/// Runtime edges the lowering calls by id. The core's edge table supplies them once per
/// program; the lowering never invents an edge.
#[derive(Clone, Copy, Debug)]
pub struct Edges {
    /// `(bytes: I64) -> Address`: collected heap cell.
    pub heap_allocate: u32,
    /// `(bytes: I64) -> Address`: bump cell in the innermost open region.
    pub region_allocate: u32,
    /// `(cell: Address, value: Tagged)`: record an old-to-young store.
    pub barrier: u32,
    /// `(payload: Tagged) -> !`: unwind to the caller's handler.
    pub unwind: u32,
}

/// Cranelift instance of [`quench_machine::Machine`] for one function.
pub struct Clif<'f, S: Sink> {
    pub(crate) builder: FunctionBuilder<'f>,
    pub(crate) sink: &'f mut S,
    pub(crate) edges: Edges,
    /// Pointer type of the target ISA.
    pub(crate) pointer: ir::Type,
    /// Blocks this function calls directly: the closed world grows from them.
    pub(crate) callees: Vec<u32>,
}

impl<'f, S: Sink> Clif<'f, S> {
    /// Lower into `builder`, whose entry block the caller already created, entered and sealed.
    pub(crate) fn new(
        builder: FunctionBuilder<'f>,
        sink: &'f mut S,
        edges: Edges,
        pointer: ir::Type,
    ) -> Self {
        Self {
            builder,
            sink,
            edges,
            pointer,
            callees: Vec::new(),
        }
    }
}
