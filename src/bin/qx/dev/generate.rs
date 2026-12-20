//! `qx gen`: rewrites the generated Rust from QuenchCode, each file whose inputs changed (its stamp).
//! `src/vm/ops_gen.rs` (the handlers, from the op forms of qc/ops by `qc/rust-ops.qc`) and
//! `src/vm/prims_gen.rs` (the primitives' bodies, by `qc/rust-prims.qc`); and the natively compiled
//! programs, one module each under `src/qc/native/` (`codegen`). A change to qc/ops, a printer or a
//! program's source is: edit, `qx gen`, rebuild.

use ql::qc::rust_ops::write_printed;

use super::codegen;

pub fn command(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: qx gen".into());
    }
    write_printed()?;
    codegen::write_all()
}
