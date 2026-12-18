//! JS switches only add modules. Discover the union with rustc, then
//! specialize the root declarations for each shard. Unclassified inputs
//! stay in every projection, including new transitive dependencies.
use super::{Discovery, Family, SOURCE, cache::Sources, family::{Module, Modules}, manifest_dir};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use syn::{Attribute, Ident, Item, Meta, Token, parse::Parser, punctuated::Punctuated};

/// Relative to the stencil root, as rustc spells it in dep-info.
pub(super) const STAGED: &str = "../../quench-runtime/src/staged";
pub(super) const ROW_BINDINGS: &str = "stencil_rows";

fn bindings(root: &Path) -> PathBuf {
    root.with_file_name(STAGED).join(ROW_BINDINGS)
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Gate {
    fixed: bool,
    call: bool,
    modules: Modules,
    element: bool,
}

impl Gate {
    fn fixed() -> Self {
        Self { fixed: true, ..Self::default() }
    }

    fn call() -> Self {
        Self { call: true, ..Self::default() }
    }

    fn module(module: Module) -> Self {
        Self { modules: Modules::one(module), ..Self::default() }
    }

    fn element() -> Self {
        Self { element: true, ..Self::default() }
    }

    fn union(self, other: Self) -> Self {
        Self {
            fixed: self.fixed || other.fixed,
            call: self.call || other.call,
            modules: self.modules.join(other.modules),
            element: self.element || other.element,
        }
    }

    fn enabled(&self, family: Family) -> bool {
        (self.fixed && family == Family::Fixed)
            || (self.call && family == Family::Call)
            || self.modules.selected(family)
            || (self.element && family.element())
    }

    fn of(attrs: &[Attribute]) -> Option<Self> {
        let cfg = attrs.iter().find(|a| a.path().is_ident("cfg"))?;
        Self::parse(cfg.parse_args().ok()?)
    }

    fn parse(meta: Meta) -> Option<Self> {
        match meta {
            Meta::Path(path) if path.is_ident("fixed_rows") => Some(Self::fixed()),
            Meta::NameValue(pair) => match family_name(&pair)?.as_str() {
                "call" => Some(Self::call()),
                "element" => Some(Self::element()),
                label => Module::ALL.iter().find(|(_, name)| *name == label)
                    .map(|&(module, _)| Self::module(module)),
            },
            Meta::List(list) => Self::compound(list),
            _ => None,
        }
    }

    fn compound(list: syn::MetaList) -> Option<Self> {
        let terms = list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .ok()?;
        if terms.first().is_some_and(|term| term.path().is_ident("fixed_rows")) {
            if list.path.is_ident("all") {
                return Some(Self::fixed());
            }
            if list.path.is_ident("any") && terms.len() == 2 {
                if let Meta::NameValue(pair) = &terms[1]
                    && family_name(pair).as_deref() == Some("wasm")
                {
                    // Wasm has a separate discovery without the JS machine.
                    return Some(Self::fixed());
                }
            }
        }
        if !list.path.is_ident("any") || terms.is_empty() {
            return None;
        }
        terms.into_iter().try_fold(Self::default(), |gate, term| {
            Some(gate.union(Self::parse(term)?))
        })
    }
}

fn family_name(pair: &syn::MetaNameValue) -> Option<String> {
    if !pair.path.is_ident("stencil_family") {
        return None;
    }
    literal(&pair.value)
}

fn literal(expr: &syn::Expr) -> Option<String> {
    let syn::Expr::Lit(lit) = expr else {
        return None;
    };
    let syn::Lit::Str(name) = &lit.lit else {
        return None;
    };
    Some(name.value())
}

fn module_file(module: &syn::ItemMod, parent: &Path, dir: &Path) -> Option<PathBuf> {
    if module.content.is_some() {
        return None;
    }
    for attr in &module.attrs {
        if attr.path().is_ident("path") {
            let Meta::NameValue(pair) = &attr.meta else {
                return None;
            };
            return Some(parent.with_file_name(literal(&pair.value)?));
        }
    }
    Some(dir.join(format!("{}.rs", module.ident)))
}

/// Only external modules and the parenthesized modules! list contribute
/// paths. Rust groups keep attributes, arguments and nested items opaque.
fn declarations(files: &mut Sources, path: &Path) -> Option<proc_macro2::TokenStream> {
    let source = files.source(path)?;
    let tokens = source.parse().ok()?;
    Some(module_items(tokens))
}

fn visit_items(tokens: proc_macro2::TokenStream, mut visit: impl FnMut(Item)) -> bool {
    let parser = |input: syn::parse::ParseStream<'_>| {
        let _attributes = input.call(Attribute::parse_inner)?;
        while !input.is_empty() {
            visit(input.parse()?);
        }
        Ok(())
    };
    parser.parse2(tokens).is_ok()
}

fn module_items(tokens: proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    use proc_macro2::{Delimiter, TokenTree};
    let mut items = Vec::new();
    let mut start = 0;
    let mut candidate = false;
    for token in tokens {
        match &token {
            TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => {
                items.truncate(start);
                candidate = false;
            }
            TokenTree::Punct(p) if p.as_char() == ';' => {
                if candidate {
                    items.push(token);
                    start = items.len();
                } else {
                    items.truncate(start);
                }
                candidate = false;
            }
            _ => {
                candidate |= matches!(&token, TokenTree::Ident(id) if id == "mod" || id == "modules");
                items.push(token);
            }
        }
    }
    items.truncate(start);
    items.into_iter().collect()
}

#[derive(Default)]
pub(super) struct Selection(Vec<(Gate, PathBuf)>);

impl Selection {
    pub(super) fn new(files: &mut Sources) -> Self {
        let mut selected = Self::default();
        let root = manifest_dir().join(SOURCE);
        let rows = bindings(&root).with_extension("rs");
        for path in [&root.with_file_name("staged_root.rs"), &root.with_file_name("staged.rs"), &root, &rows] {
            if let Some(tokens) = declarations(files, path) {
                selected.append(path, None, tokens);
            }
        }
        // A module owns its declared children, never an entire directory.
        for i in 0..selected.0.len() {
            let gate = selected.0[i].0;
            let dir = selected.0[i].1.with_extension("");
            if !dir.is_dir() {
                continue;
            }
            let path = selected.0[i].1.clone();
            if let Some(tokens) = declarations(files, &path) {
                selected.append(&path, Some(gate), tokens);
            }
        }
        selected.0.extend(
            Module::LEAVES
                .iter()
                .map(|&(leaf, path)| (Gate::module(leaf), root.with_file_name(path))),
        );
        selected.0.sort_unstable_by(|a, b| a.1.cmp(&b.1));
        selected
    }

    /// Fold every unconditional input once, even when a gated runtime
    /// module sorts before most of the shared staged sources.
    pub(super) fn split(
        &self,
        mut all: BTreeSet<PathBuf>,
    ) -> (BTreeSet<PathBuf>, Tail<'_>) {
        let tail = self.0.chunk_by(|a, b| a.1 == b.1)
            .filter_map(|group| Some((all.take(&group[0].1)?, group)))
            .collect();
        (all, Tail(tail))
    }

    fn register(&mut self, path: &Path, item: Item) {
        match item {
            Item::Mod(module) => {
                if let Some(gate) = Gate::of(&module.attrs)
                    && let Some(file) = module_file(&module, path, path.parent().unwrap())
                {
                    self.0.push((gate, file));
                }
            }
            Item::Macro(call) if call.mac.path.is_ident("modules") => {
                let Some(gate) = Gate::of(&call.attrs) else {
                    return;
                };
                let Ok(names) = call
                    .mac
                    .parse_body_with(Punctuated::<Ident, Token![,]>::parse_terminated)
                else {
                    return;
                };
                self.0.extend(
                    names
                        .into_iter()
                        .map(|id| (gate.clone(), path.with_file_name(format!("{id}.rs")))),
                );
            }
            _ => {}
        }
    }

    fn append(&mut self, path: &Path, inherited: Option<Gate>, tokens: proc_macro2::TokenStream) {
        let start = self.0.len();
        let dir = path.with_extension("");
        if !visit_items(tokens, |item| match inherited {
            None => self.register(path, item),
            Some(gate) => {
                if let Item::Mod(module) = item
                    && let Some(file) = module_file(&module, path, &dir)
                {
                    self.0.push((gate, file));
                }
            }
        }) {
            self.0.truncate(start);
        }
    }
}

/// Bind each discovered path to its declarations once. Preserve path order for
/// the cache fold and keep every watched path even if no shard selects it.
pub(super) struct Tail<'a>(Vec<(PathBuf, &'a [(Gate, PathBuf)])>);

impl Tail<'_> {
    pub(super) fn into_paths(self) -> impl Iterator<Item = PathBuf> {
        self.0.into_iter().map(|(path, _)| path)
    }

    pub(super) fn project(&self, family: Family) -> impl Iterator<Item = &PathBuf> + Clone {
        let machine = Discovery::of(family) == Discovery::Machine;
        self.0.iter().filter_map(move |(path, gates)| {
            (!machine || gates.iter().all(|(gate, _)| gate.enabled(family))).then_some(path)
        })
    }
}

#[cfg(test)]
#[path = "selection/tests.rs"]
mod tests;
