//! `edge-seal`: an `impl ... __edge::Sealed for ...` outside crates/quench-edge. The edge's mint
//! (`EdgeMint::prove`) is callable only on a type that implements the sealing supertrait, so a second
//! implementor would mint proofs no check made. Never grandfathered: each impl is a violation.

use std::path::Path;

use quote::ToTokens;
use syn::visit::Visit;

/// The one crate that may implement the sealing trait.
const OWNER: &str = "crates/quench-edge";
const SEALING_TRAIT: &str = "__edge::Sealed";

/// Records each sealing impl in `syntax` as a finding, unless `file` lies in the owner crate.
pub fn scan(file: &str, syntax: &syn::File, found: &mut Vec<String>) {
    if Path::new(file).starts_with(OWNER) {
        return;
    }
    Impls { file, found }.visit_file(syntax);
}

/// Reports each finding on stderr and returns how many there are.
pub fn report(found: &[String]) -> usize {
    for finding in found {
        eprintln!("edge-seal: {finding}");
    }
    found.len()
}

struct Impls<'a> {
    file: &'a str,
    found: &'a mut Vec<String>,
}

impl<'ast> Visit<'ast> for Impls<'_> {
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if let Some((_, path, _)) = &item.trait_ {
            let trait_path = path.to_token_stream().to_string().replace(' ', "");
            if trait_path.ends_with(SEALING_TRAIT) {
                self.found.push(format!("{}: implements the edge seal outside quench-edge", self.file));
            }
        }
        syn::visit::visit_item_impl(self, item);
    }
}
