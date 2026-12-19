//! Rust copies: function bodies with identical tokens, and module-level constants and statics with
//! the same name, type and value. Comments and whitespace are not tokens, so they never tell two bodies
//! apart. Only `src/` and `qc-macro/` are compared.

use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use syn::visit::Visit;

use super::sources::Corpus;
use super::{Findings, Rule, Site};

/// A body with fewer tokens is an accessor or a forwarding shim, whose repetition holds no knowledge.
const MIN_BODY_TOKENS: usize = 40;
/// The directories whose code is compared.
const COMPARED: &[&str] = &["src/", "qc-macro/"];

pub fn scan(corpus: &Corpus, found: &mut Findings) {
    for file in corpus
        .rust
        .iter()
        .filter(|file| COMPARED.iter().any(|dir| file.path.starts_with(dir)))
    {
        let mut copies = Copies {
            file: &file.path,
            depth: 0,
            found,
        };
        copies.visit_file(&file.syntax);
    }
}

/// Visits one file's items. `depth` counts the function bodies around the item being visited: a
/// constant inside a body is local to it, not a module-level fact.
struct Copies<'a> {
    file: &'a str,
    depth: usize,
    found: &'a mut Findings,
}

impl Copies<'_> {
    fn site(&self, ident: &syn::Ident) -> Site {
        Site {
            file: self.file.to_owned(),
            line: ident.span().start().line,
            name: ident.to_string(),
        }
    }

    fn constant(&mut self, ident: &syn::Ident, ty: &impl ToTokens, expr: &syn::Expr) {
        if self.depth > 0 || ident == "_" {
            return;
        }
        // Two names with one value are two facts (`ESCAPE` and `PERCENT`); one name with one value is one.
        let mut key = format!(
            "{ident}: {} = {}",
            ty.to_token_stream(),
            expr.to_token_stream()
        );
        // A macro (`include_str!`, `env!`) expands against its own file.
        if matches!(expr, syn::Expr::Macro(_)) {
            key.push_str(&format!(" @{}", self.file));
        }
        let site = self.site(ident);
        self.found.record(Rule::Constant, key, site);
    }

    /// Records a body with enough tokens, then visits it as a nested scope.
    fn function<'ast>(&mut self, ident: &syn::Ident, block: &'ast syn::Block)
    where
        Self: Visit<'ast>,
    {
        let tokens = block.to_token_stream();
        if token_count(tokens.clone()) >= MIN_BODY_TOKENS {
            let site = self.site(ident);
            self.found.record(Rule::Function, tokens.to_string(), site);
        }
        self.depth += 1;
        Visit::visit_block(self, block);
        self.depth -= 1;
    }
}

/// The number of tokens in `tokens`, a group counting as one token plus its contents.
fn token_count(tokens: TokenStream) -> usize {
    tokens
        .into_iter()
        .map(|tree| match tree {
            TokenTree::Group(group) => 1 + token_count(group.stream()),
            _ => 1,
        })
        .sum()
}

impl<'ast> Visit<'ast> for Copies<'_> {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.function(&item.sig.ident, &item.block);
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.function(&item.sig.ident, &item.block);
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        self.constant(&item.ident, &item.ty, &item.expr);
        syn::visit::visit_item_const(self, item);
    }

    fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
        self.constant(&item.ident, &item.ty, &item.expr);
        syn::visit::visit_item_static(self, item);
    }
}
