//! `qx gen`: rewrites the generated Rust from QuenchCode, each file whose inputs changed (its stamp).
//! `src/vm/ops_gen.rs` (the handlers, from the op forms of qc/ops by `qc/rust-ops.qc`) and
//! `src/vm/prims_gen.rs` (the primitives' bodies, by `qc/rust-prims.qc`); and the natively compiled
//! programs, one module each under `src/qc/native/` (`codegen`). The generated compilers
//! (`qc/gen/*.qc`, `project::GENERATED`) come first: the native modules are made from them. A change
//! to qc/ops, a printer, an interpreter or a program's source is: edit, `qx gen`, rebuild.

use ql::qc::mix::project;
use ql::qc::rust_ops::write_printed;

use super::codegen;
use super::tree;

pub fn command(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: qx gen".into());
    }
    let compilers = write_compilers()?;
    write_printed(&tree::read)?;
    codegen::write_all()?;
    tree::write_table()?;
    if compilers {
        eprintln!("qx gen: a generated compiler changed; run qx gen again (each is made by the compiler on disk)");
    }
    Ok(())
}

/// Writes each generated compiler whose text changed, in table order (the seed first). Returns
/// whether any changed: each is made by the compiler on disk, so a changed one needs another run.
fn write_compilers() -> Result<bool, String> {
    let mut changed = false;
    for (interp, path) in project::GENERATED {
        let text = project::generated_text(interp, &tree::read)?;
        let file = ql::root().join(path);
        if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
            changed = true;
        }
    }
    Ok(changed)
}
