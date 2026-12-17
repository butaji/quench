//! JS switches only add modules. Discover the union with rustc, then
//! specialize the root declarations for each shard. Unclassified inputs
//! stay in every projection, including new transitive dependencies.
use super::{Discovery, Family, SOURCE, cache::Sources, family::Leaf, manifest_dir};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use syn::{Attribute, Ident, Item, Meta, Token, punctuated::Punctuated};

/// Relative to the stencil root, as rustc spells it in dep-info.
pub(super) const STAGED: &str = "../../quench-runtime/src/staged";
pub(super) const ROW_BINDINGS: &str = "stencil_rows";

fn bindings(root: &Path) -> PathBuf {
    root.with_file_name(STAGED).join(ROW_BINDINGS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gate {
    Fixed,
    Calls,
    Numeric,
    Heap,
    Element,
    Array,
    Staged,
    Leaf(Leaf),
}

impl Gate {
    fn enabled(self, family: Family) -> bool {
        match self {
            Self::Fixed => family == Family::Fixed,
            Self::Calls => matches!(family, Family::Fixed | Family::Call),
            Self::Numeric => family.numeric(),
            Self::Leaf(leaf) => leaf.enabled(family),
            Self::Element => family.element(),
            Self::Array => family.array(),
            Self::Heap => family.uses_heap(),
            Self::Staged => family.staged(),
        }
    }

    fn of(attrs: &[Attribute]) -> Option<Self> {
        let cfg = attrs.iter().find(|a| a.path().is_ident("cfg"))?;
        match cfg.parse_args::<Meta>().ok()? {
            Meta::NameValue(pair) => match family_name(&pair)?.as_str() {
                "numeric" => Some(Self::Numeric),
                "element" => Some(Self::Element),
                "array" => Some(Self::Array),
                "heap" => Some(Self::Heap),
                "staged" => Some(Self::Staged),
                _ => None,
            },
            Meta::List(list) => Self::compound(list),
            _ => None,
        }
    }

    fn compound(list: syn::MetaList) -> Option<Self> {
        let terms = list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .ok()?;
        if !terms.first()?.path().is_ident("fixed_rows") {
            return None;
        }
        if list.path.is_ident("all") {
            return Some(Self::Fixed);
        }
        if !list.path.is_ident("any") || terms.len() != 2 {
            return None;
        }
        let Meta::NameValue(pair) = terms.last()? else {
            return None;
        };
        match family_name(pair)?.as_str() {
            "call" => Some(Self::Calls),
            // Wasm has a separate discovery without the JS machine.
            "wasm" => Some(Self::Fixed),
            _ => None,
        }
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

/// Discard function bodies before building the syntax tree. An external
/// module declaration has no body, and modules! uses a parenthesized list.
fn declarations(files: &mut Sources, path: &Path) -> Vec<Item> {
    use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
    let Some(tokens) = files
        .source(path)
        .and_then(|s| s.parse::<TokenStream>().ok())
    else {
        return Vec::new();
    };
    let items = tokens.into_iter().map(|token| match token {
        TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => {
            TokenTree::Group(Group::new(Delimiter::Brace, TokenStream::new()))
        }
        other => other,
    });
    syn::parse2::<syn::File>(items.collect())
        .map(|file| file.items)
        .unwrap_or_default()
}

#[derive(Default)]
pub(super) struct Selection(Vec<(Gate, PathBuf)>);

impl Selection {
    pub(super) fn new(files: &mut Sources) -> Self {
        let mut selected = Self::default();
        let root = manifest_dir().join(SOURCE);
        let rows = bindings(&root).with_extension("rs");
        for path in [&root.with_file_name("staged_root.rs"), &root, &rows] {
            for item in declarations(files, path) {
                selected.register(path, item);
            }
        }
        // A module owns its declared children, never an entire directory.
        for i in 0..selected.0.len() {
            let (gate, path) = &selected.0[i];
            let dir = path.with_extension("");
            if !dir.is_dir() {
                continue;
            }
            let children: Vec<_> = declarations(files, path)
                .into_iter()
                .filter_map(|item| {
                    let Item::Mod(module) = item else { return None };
                    Some((*gate, module_file(&module, path, &dir)?))
                })
                .collect();
            selected.0.extend(children);
        }
        selected.0.extend(
            Leaf::ALL
                .iter()
                .map(|&(leaf, _, path)| (Gate::Leaf(leaf), root.with_file_name(path))),
        );
        selected
    }

    /// Fold every unconditional input once, even when a gated runtime
    /// module sorts before most of the shared staged sources.
    pub(super) fn split(
        &self,
        mut all: BTreeSet<PathBuf>,
    ) -> (BTreeSet<PathBuf>, BTreeSet<PathBuf>) {
        let tail = self.0.iter().filter_map(|(_, path)| all.take(path)).collect();
        (all, tail)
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
                        .map(|id| (gate, path.with_file_name(format!("{id}.rs")))),
                );
            }
            _ => {}
        }
    }

    pub(super) fn project<'a>(
        &self,
        family: Family,
        all: &'a BTreeSet<PathBuf>,
    ) -> BTreeSet<&'a PathBuf> {
        let mut sources: BTreeSet<_> = all.iter().collect();
        if Discovery::of(family) == Discovery::Machine {
            for (gate, file) in &self.0 {
                if !gate.enabled(family) {
                    sources.remove(file);
                }
            }
        }
        sources
    }
}

#[test]
fn every_projection_keeps_unknown_dependencies() {
    use super::library::{ADD, COUNTED_STEP, JUMP_FALSE_NF, LT, MOVE, NOT, POLL_COUNT};
    let selection = Selection::new(&mut Sources::new());
    let path = |file: &str| manifest_dir().join(SOURCE).with_file_name(file);
    let paths = [
        "entry.rs",
        "direct_frame/lane.rs",
        "heap_rows/guard_rows.rs",
        "numeric/arith.rs",
        "numeric/math.rs",
        "numeric/unknown.rs",
        "places.rs",
        "../../aaa_unknown.rs",
        "numeric/relation.rs",
        "direct_frame.rs",
        "numeric/control.rs",
        "numeric/transfer.rs",
        "numeric/window.rs",
        "numeric/truth.rs",
    ]
    .map(path);
    let all = BTreeSet::from(paths.clone());
    let (common, tail) = selection.split(all.clone());
    assert!(common.contains(&paths[7]));
    let check = |family, indices: &[usize]| {
        let expected: BTreeSet<_> = indices.iter().map(|&i| &paths[i]).chain([&paths[7]]).collect();
        let selected = selection.project(family, &tail);
        let projected: BTreeSet<_> = common.iter().chain(selected).collect();
        assert_eq!(projected, expected);
        assert_eq!(selection.project(family, &all), expected);
    };
    check(Family::Fixed, &[0, 1, 5, 6, 9]);
    check(Family::Call, &[1, 5, 6, 9]);
    let fields = Family::heap(super::library::FIELD_ROW);
    check(fields, &[2, 5, 6]);
    check(Family::number(ADD), &[3, 5, 6]);
    check(Family::number(POLL_COUNT), &[5, 6, 10]);
    check(Family::number(MOVE), &[5, 6, 11]);
    check(Family::number(COUNTED_STEP), &[5, 6, 12]);
    check(Family::number(JUMP_FALSE_NF).join(Family::number(NOT)), &[5, 6, 13]);
    check(Family::number(LT), &[5, 6, 8]);
    check(Family::number(ADD).join(Family::number(LT)), &[3, 5, 6, 8]);
    check(Family::number(ADD).join(fields), &[2, 3, 5, 6]);
    for family in [Family::Wasm, Family::Regexp] {
        assert_eq!(selection.project(family, &all), all.iter().collect());
    }
}

#[test]
fn stencil_bindings_follow_their_family() {
    use super::library::ADD;
    let selection = Selection::new(&mut Sources::new());
    let root = manifest_dir().join(SOURCE);
    let rows = bindings(&root);
    let heap = [
        rows.join("heap.rs"), rows.join("environment.rs"), rows.join("keys.rs"),
        rows.join("property.rs"), root.with_file_name("places_property.rs"),
        root.with_file_name("places_environment.rs"), root.with_file_name("places_names.rs"),
    ];
    let numeric = [root.with_file_name("numeric/arith.rs")];
    let staged = [rows.join("values.rs"), root.with_file_name("staged_rows.rs")];
    let elements = [
        rows.join("elements.rs"), root.with_file_name("element_rows.rs"),
        root.with_file_name("places_view.rs"), root.with_file_name("places_heap.rs"),
    ];
    let arrays = [elements.as_slice(), &[root.with_file_name("array_rows.rs")]].concat();
    let families = [
        (Family::number(ADD), numeric.as_slice()),
        (Family::heap(super::library::FIELD_ROW), heap.as_slice()),
        (Family::heap(super::library::STAGED_FIRST), staged.as_slice()),
        (Family::heap(super::library::TYPED_INDEX_ROW), elements.as_slice()),
        (Family::heap(super::library::APPEND_ROW), arrays.as_slice()),
    ];
    let all = families.iter().flat_map(|(_, files)| files.iter().cloned()).collect();
    let (common, tail) = selection.split(all);
    assert!(common.is_empty());
    for (family, files) in families {
        assert_eq!(selection.project(family, &tail), files.iter().collect());
    }
    let mixed = families.into_iter().map(|(family, _)| family).reduce(Family::join).unwrap();
    assert_eq!(selection.project(mixed, &tail), tail.iter().collect());
    assert!(selection.project(Family::Call, &tail).is_empty());
}
