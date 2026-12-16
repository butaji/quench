//! Calls and raises: direct, edge, cell and indirect calls, and the two raise forms.

use cranelift_codegen::ir::{self, AbiParam, FuncRef, InstBuilder, MemFlags, TrapCode, Value};
use quench_machine::{Callee, Raise, Signature};

use crate::{Clif, Sink};

/// User trap code that terminates a block after a non-returning edge. It is never reached.
const UNREACHABLE_TRAP_CODE: u8 = 1;

impl<S: Sink> Clif<'_, S> {
    /// Cranelift signature of a machine signature: one ABI parameter or return per slot,
    /// with the calling convention of the function being built.
    pub(crate) fn ir_signature(&self, signature: &Signature) -> ir::Signature {
        let mut sig = ir::Signature::new(self.builder.func.signature.call_conv);
        sig.params.extend(
            signature
                .params
                .iter()
                .map(|&slot| AbiParam::new(self.ty(slot))),
        );
        sig.returns.extend(
            signature
                .results
                .iter()
                .map(|&slot| AbiParam::new(self.ty(slot))),
        );
        sig
    }

    /// Emit a call to `callee` with `args` and return its results. The callee form is a fact
    /// proven before lowering; no check is emitted for it.
    pub(crate) fn emit_call(
        &mut self,
        callee: Callee<Value>,
        signature: &Signature,
        args: &[Value],
    ) -> Vec<Value> {
        let sig = self.ir_signature(signature);
        match callee {
            Callee::Direct(id) => {
                let f = self.sink.direct(&mut self.builder.func, id, &sig);
                self.call_func(f, args)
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
                self.current = None;
            }
        }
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
