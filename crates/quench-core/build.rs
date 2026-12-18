//! Generates the built-in DSL module list from `dsl/modules.txt`: one `BUILT_IN` table of every
//! module's kind, name and text, which `dsl` includes. The list is checked here, at build time.

#[path = "src/dsl_manifest.rs"]
mod dsl_manifest;

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("dsl");
    let manifest = dir.join("modules.txt");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(&manifest).unwrap_or_else(|e| panic!("cannot read {}: {e}", manifest.display()));
    let entries = dsl_manifest::parse(&text).unwrap_or_else(|e| panic!("{e}"));
    let mut table = String::from("/// Every manifest module, built in: `(kind, name, text)`, in manifest order.\npub static BUILT_IN: &[(Kind, &str, &str)] = &[\n");
    for entry in entries {
        let file = dir.join(format!("{}.qc", entry.name));
        println!("cargo:rerun-if-changed={}", file.display());
        writeln!(
            table,
            "    (Kind::{:?}, {:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/dsl/{}.qc\"))),",
            entry.kind, entry.name, entry.name
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
    table.push_str("];\n");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap_or_else(|e| panic!("OUT_DIR: {e}"))).join("dsl_built_in.rs");
    std::fs::write(&out, table).unwrap_or_else(|e| panic!("cannot write {}: {e}", out.display()));
}
