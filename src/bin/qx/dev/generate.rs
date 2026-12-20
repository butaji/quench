//! `qx gen`: prints the generated Rust from QuenchCode: `src/vm/ops_gen.rs` (the handlers, from the op
//! forms of qc/ops by `qc/rust-ops.qc`) and `src/vm/prims_gen.rs` (the primitives' bodies, by
//! `qc/rust-prims.qc`), each formatted by rustfmt. A change to qc/ops or a printer is: edit, `qx gen`
//! (with the build that has the previous files), rebuild.

use ql::qc::rust_ops::{OUTPUT, PRIMS_OUTPUT, render, render_prims};

pub fn command(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: qx gen".into());
    }
    for (path, text) in [(OUTPUT, render()?), (PRIMS_OUTPUT, render_prims()?)] {
        let full = ql::root().join(path);
        std::fs::write(&full, text).map_err(|e| format!("{}: {e}", full.display()))?;
    }
    Ok(())
}
