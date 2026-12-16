//! Specialize the operation catalog before shard compilation.
use super::{build_write, cache::Sources, fnv::Fnv128};
use std::{fs, path::Path};

pub(super) const FILE: &str = "operation_kinds.rs";

/// The raw source includes documentation and cfgs, both preserved in the expansion.
pub(super) fn write(out: &Path, files: &mut Sources) {
    const SOURCE: &str = "../quench-runtime/src/staged/operation/variants.rs";
    println!("cargo::rerun-if-changed={SOURCE}");
    let source = fs::read_to_string(SOURCE).expect("read operation variants");
    let output = out.join(FILE);
    // Bind the expander, naming rules and resolved syn/quote versions. A standalone
    // build without a workspace lockfile still expands directly.
    if let Ok(lock) = fs::read("../../Cargo.lock") {
        let mut rule = Fnv128::new();
        rule.field(include_bytes!("operations.rs"));
        rule.field(include_bytes!("../../quench-macros/src/operation_kinds.rs"));
        rule.field(include_bytes!("../../quench-macros/src/naming.rs"));
        rule.field(&lock);
        files.generate(&output, rule, &source, operation_source)
    } else {
        build_write::write_if_changed(&output, operation_source(&source))
    }
    .expect("write stencil operation kinds");
}

fn operation_source(source: &str) -> String {
    use quote::ToTokens;
    let file = syn::parse_file(source).expect("parse operation variants");
    let mut tokens = proc_macro2::TokenStream::new();
    for item in file.items {
        match item {
            syn::Item::Enum(mut op) if op.ident == "Operation" => {
                op.attrs.retain(|attr| {
                    !attr
                        .path()
                        .segments
                        .last()
                        .is_some_and(|s| s.ident == "operation_kinds")
                });
                tokens.extend(super::operation_kinds::derive_operation_kinds::<false>(op));
            }
            other => other.to_tokens(&mut tokens),
        }
    }
    tokens.to_string()
}
