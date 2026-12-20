//! `qx gen`: prints the generated Rust from QuenchCode. `src/vm/ops_gen.rs` (the handlers, from the op
//! forms of qc/ops by `qc/rust-ops.qc`) and `src/vm/prims_gen.rs` (the primitives' bodies, by
//! `qc/rust-prims.qc`), each formatted by rustfmt; and the natively compiled programs, one module each
//! under `src/qc/native/` (`codegen`). A change to qc/ops, a printer or a program's source is: edit,
//! `qx gen`, rebuild.

use ql::qc::rust_ops::{OUTPUT, PRIMS_OUTPUT, render, render_prims};

use super::codegen;

pub fn command(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: qx gen".into());
    }
    for (path, text) in [(OUTPUT, render()?), (PRIMS_OUTPUT, render_prims()?)] {
        let full = ql::root().join(path);
        std::fs::write(&full, text).map_err(|e| format!("{}: {e}", full.display()))?;
    }
    codegen::write_all()
}
