//! Metrics that count private homes of a fact: memo, cache, hint and proof types, and epoch fields.

use syn::Item;

use super::module_items;

const FACT_HOME_SUFFIXES: &[&str] = &["Memo", "Memos", "Cache", "Hint", "Hints", "Proof", "Proofs"];
const EPOCH_SUFFIX: &str = "epoch";

/// Types whose name says they hold a private copy of a fact (memo, cache, hint, proof): each one
/// is a home the one fact store replaces (principle P1).
pub fn fact_homes(file: &syn::File) -> usize {
    module_items(&file.items)
        .into_iter()
        .filter(|item| {
            matches!(item, Item::Struct(found) if {
                let name = found.ident.to_string();
                FACT_HOME_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
            })
        })
        .count()
}

/// Struct fields named `*epoch`: each is a validity counter a reader compares per use, which a
/// code dependency replaces for stable facts (P1).
pub fn epoch_fields(file: &syn::File) -> usize {
    module_items(&file.items)
        .into_iter()
        .map(|item| match item {
            Item::Struct(found) => found
                .fields
                .iter()
                .filter(|field| {
                    field
                        .ident
                        .as_ref()
                        .is_some_and(|name| name.to_string().ends_with(EPOCH_SUFFIX))
                })
                .count(),
            _ => 0,
        })
        .sum()
}
