//! Slow paths: functions a fast path leaves to when the fact it needed was not proven (a miss, a generic or
//! general step, a fallback, a deopt). Each is a place where a fact proven at the edge would delete the path.

use syn::visit::Visit;

use crate::shape::is_test;

/// The words of a slow path's name (its `_`-separated parts).
const SLOW_WORDS: [&str; 8] = ["miss", "misses", "slow", "fallback", "generic", "general", "deopt", "bailout"];
/// The attribute that marks a path the compiler should keep out of the way of the fast one.
const COLD: &str = "cold";

struct SlowPaths(usize);

impl SlowPaths {
    fn note(&mut self, attrs: &[syn::Attribute], name: &syn::Ident) {
        self.0 += usize::from(marked_cold(attrs) || slow_name(&name.to_string()));
    }
}

/// `#[cold]`, or a `#[cfg_attr(.., cold, ..)]` that names it.
fn marked_cold(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident(COLD)
            || (attr.path().is_ident("cfg_attr")
                && attr.meta.require_list().is_ok_and(|list| {
                    list.tokens.clone().into_iter().any(|token| {
                        matches!(token, proc_macro2::TokenTree::Ident(ident) if ident == COLD)
                    })
                }))
    })
}

fn slow_name(name: &str) -> bool {
    name.split('_').any(|word| SLOW_WORDS.contains(&word))
}

impl<'ast> Visit<'ast> for SlowPaths {
    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        self.note(&function.attrs, &function.sig.ident);
        syn::visit::visit_item_fn(self, function);
    }

    fn visit_impl_item_fn(&mut self, function: &'ast syn::ImplItemFn) {
        self.note(&function.attrs, &function.sig.ident);
        syn::visit::visit_impl_item_fn(self, function);
    }

    fn visit_trait_item_fn(&mut self, function: &'ast syn::TraitItemFn) {
        if function.default.is_some() {
            self.note(&function.attrs, &function.sig.ident);
        }
        syn::visit::visit_trait_item_fn(self, function);
    }

    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if !is_test(&module.attrs) {
            syn::visit::visit_item_mod(self, module);
        }
    }
}

/// Functions marked cold or named for a miss, a slow, generic or general step, a fallback, a deopt or a bailout,
/// outside test modules.
pub fn slow_paths(file: &syn::File) -> usize {
    let mut found = SlowPaths(0);
    found.visit_file(file);
    found.0
}
