//! `qx gen`: prints `src/vm/ops_gen.rs` from the op forms of qc/ops (`qc/rust-ops.qc`), formatted by
//! rustfmt. A change to qc/ops is: edit, `qx gen` (with the build that has the previous file), rebuild.

use ql::qc::rust_ops::{OUTPUT, render};

pub fn command(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: qx gen".into());
    }
    let path = ql::root().join(OUTPUT);
    std::fs::write(&path, render()?).map_err(|e| format!("{}: {e}", path.display()))
}
