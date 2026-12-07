//! `outlined-closure`: a closure handed to a row combinator that selects by a const `KIND`
//! (`gated::<KIND, …>(|| …)`, `admitted::<KIND, …>(|| …)`) without `#[inline(always)]`, counted
//! per file outside tests. Each such combinator is `#[inline(always)]`, but the closure is its
//! own function: one that calls a large row is outlined, the operation reaches it by pointer,
//! and every site fact the caller held as a constant is decided again at run time (the
//! interpreter's Number add ran 85 instructions for one `x + 1`). The counts join the
//! shrink-only measures in `oversized.txt`.

use quote::ToTokens;
use syn::visit::Visit;

use crate::shape::Measures;

/// The const parameter whose turbofish marks a row combinator.
const SELECTOR: &str = "KIND";

pub fn scan(file: &str, syntax: &syn::File, measures: &mut Measures) {
    let mut found = Outlined(0);
    found.visit_file(syntax);
    if found.0 > 0 {
        measures.insert(format!("outlined-closure {file}"), found.0);
    }
}

struct Outlined(usize);

/// Whether `func` names a function by a turbofish whose first argument is `SELECTOR`.
fn selects_by_kind(func: &syn::Expr) -> bool {
    let syn::Expr::Path(path) = func else {
        return false;
    };
    path.path.segments.last().is_some_and(|last| match &last.arguments {
        syn::PathArguments::AngleBracketed(arguments) => arguments
            .args
            .first()
            .is_some_and(|first| first.to_token_stream().to_string() == SELECTOR),
        _ => false,
    })
}

fn inlined(closure: &syn::ExprClosure) -> bool {
    closure
        .attrs
        .iter()
        .any(|attr| attr.to_token_stream().to_string().replace(' ', "") == "#[inline(always)]")
}

impl<'ast> Visit<'ast> for Outlined {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if selects_by_kind(&call.func) {
            self.0 += call
                .args
                .iter()
                .filter(|arg| matches!(arg, syn::Expr::Closure(closure) if !inlined(closure)))
                .count();
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !crate::shape::is_test(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }
}
