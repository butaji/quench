//! Calls and raises: direct, edge, cell and indirect calls, and the two raise forms.

use cranelift_codegen::ir::{self, FuncRef, InstBuilder, MemFlags, TrapCode, Value};
use quench_machine::{Callee, Raise, Signature};

use crate::{Clif, Sink};

/// User trap code that terminates a block after a non-returning edge. It is never reached.
const UNREACHABLE_TRAP_CODE: u8 = 1;

impl<S: Sink> Clif<'_, S> {
    /// Emit a call to `callee` with `args` and return its results. The callee form is a fact
    /// proven before lowering; no check is emitted for it.
    pub(crate) fn emit_call(
        &mut self,
        callee: Callee<Value>,
        signature: &Signature,
        args: &[Value],
    ) -> Vec<Value> {
        let sig = crate::slots::ir_signature(
            signature,
            self.builder.func.signature.call_conv,
            self.pointer,
        );
        match callee {
            Callee::Direct(id) => {
                self.callees.push(id);
                self.call_direct_with(id, sig, args)
            }
            Callee::Edge(id) => {
                let f = self.sink.edge(&mut self.builder.func, id, &sig);
                self.call_func(f, args)
            }
            Callee::Cell(id) => {
                // The cell holds the current code address. The mutation edge that changes the
                // fact repatches the cell, so the call reads it fresh and performs no check.
                let gv = self.sink.cell(&mut self.builder.func, id);
                let cell = self.builder.ins().symbol_value(self.pointer, gv);
                let code = self
                    .builder
                    .ins()
                    .load(self.pointer, MemFlags::trusted(), cell, 0);
                self.call_code(sig, code, args)
            }
            Callee::Indirect(code) => self.call_code(sig, code, args),
        }
    }

    /// Emit a raise of `payload` (a Tagged value) to `to`. Control does not continue past it.
    pub(crate) fn emit_raise(&mut self, to: Raise<ir::Block>, payload: Value) {
        match to {
            // A handler label takes exactly one Tagged parameter: the payload.
            Raise::Handler(label) => self.emit_jump(label, &[payload]),
            Raise::Unwind => {
                let unwind = self.edges.unwind;
                self.call_edge(unwind, &[ir::types::I64], &[], &[payload]);
                // The trap is the terminator after the non-returning unwind edge. It marks the
                // end of the block for Cranelift; it is not a check.
                let code = TrapCode::unwrap_user(UNREACHABLE_TRAP_CODE);
                self.builder.ins().trap(code);
            }
        }
    }

    /// Tail-call `code` with the current function's signature. The caller emits nothing after it.
    pub(crate) fn emit_tail(&mut self, code: Value, args: &[Value]) {
        let sig = self.builder.func.signature.clone();
        let sref = self.builder.import_signature(sig);
        self.builder.ins().return_call_indirect(sref, code, args);
    }

    /// Direct call of block `id` with the Cranelift signature `sig`, returning its results. The
    /// signature is the caller's to choose, so a function in another convention can be called.
    /// Does not record the callee; [`Self::emit_call`] does for `Callee::Direct`.
    pub(crate) fn call_direct_with(
        &mut self,
        id: u32,
        sig: ir::Signature,
        args: &[Value],
    ) -> Vec<Value> {
        let f = self.sink.direct(&mut self.builder.func, id, &sig);
        self.call_func(f, args)
    }

    /// Direct call through a function reference `f`, returning its results.
    fn call_func(&mut self, f: FuncRef, args: &[Value]) -> Vec<Value> {
        let inst = self.builder.ins().call(f, args);
        self.builder.inst_results(inst).to_vec()
    }

    /// Indirect call through the code address `code`, with the signature `sig`.
    fn call_code(&mut self, sig: ir::Signature, code: Value, args: &[Value]) -> Vec<Value> {
        let sref = self.builder.import_signature(sig);
        let inst = self.builder.ins().call_indirect(sref, code, args);
        self.builder.inst_results(inst).to_vec()
    }
}
