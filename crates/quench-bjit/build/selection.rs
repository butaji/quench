//! JS switches only add modules. Discover the union with rustc, then
//! specialize the root declarations for each shard. Unclassified inputs
//! stay in every projection, including new transitive dependencies.
use super::{Discovery, Family, SOURCE, cache::Sources, family::Module, manifest_dir};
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum Gate {
    Fixed,
    Calls,
    Module(Module),
    Any(Vec<Gate>),
    Element,
}

impl Gate {
    fn enabled(&self, family: Family) -> bool {
        match self {
            Self::Fixed => family == Family::Fixed,
            Self::Calls => matches!(family, Family::Fixed | Family::Call),
            Self::Module(module) => module.enabled(family),
            Self::Element => family.element(),
            Self::Any(terms) => terms.iter().any(|gate| gate.enabled(family)),
        }
    }

    fn of(attrs: &[Attribute]) -> Option<Self> {
        let cfg = attrs.iter().find(|a| a.path().is_ident("cfg"))?;
        Self::parse(cfg.parse_args().ok()?)
    }

    fn parse(meta: Meta) -> Option<Self> {
        match meta {
            Meta::NameValue(pair) => match family_name(&pair)?.as_str() {
                "element" => Some(Self::Element),
                label => Module::ALL.iter().find(|(_, name)| *name == label)
                    .map(|&(module, _)| Self::Module(module)),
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
            // An unknown alternative keeps the entire source unconditional.
            if !list.path.is_ident("any") {
                return None;
            }
            return terms.into_iter().map(Self::parse).collect::<Option<_>>().map(Self::Any);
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

/// Only external modules and the parenthesized modules! list contribute
/// paths. Rust groups keep attributes, arguments and nested items opaque.
fn declarations(files: &mut Sources, path: &Path) -> Vec<Item> {
    files.source(path).and_then(|s| s.parse().ok())
        .and_then(|tokens| syn::parse2::<syn::File>(module_items(tokens)).ok())
        .map(|file| file.items)
        .unwrap_or_default()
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
                    Some((gate.clone(), module_file(&module, path, &dir)?))
                })
                .collect();
            selected.0.extend(children);
        }
        selected.0.extend(
            Module::LEAVES
                .iter()
                .map(|&(leaf, path)| (Gate::Module(leaf), root.with_file_name(path))),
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
impl Tail<'_> {
    fn paths(&self) -> BTreeSet<&PathBuf> {
        self.0.iter().map(|(path, _)| path).collect()
    }

    fn selected(&self, family: Family) -> BTreeSet<&PathBuf> {
        self.project(family).collect()
    }
}

#[cfg(test)]
fn projection_paths() -> [PathBuf; 14] {
    let path = |file: &str| manifest_dir().join(SOURCE).with_file_name(file);
    [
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
    .map(path)
}

#[test]
fn repeated_paths_preserve_all_constraints_and_hash_order() {
    let a = PathBuf::from("a.rs");
    let b = PathBuf::from("b.rs");
    let selection = Selection(vec![
        (Gate::Calls, a.clone()),
        (Gate::Fixed, a.clone()),
        (Gate::Calls, b.clone()),
    ]);
    let (common, tail) = selection.split(BTreeSet::from([b.clone(), a.clone()]));
    assert!(common.is_empty());
    assert!(tail.project(Family::Fixed).eq([&a, &b]));
    assert!(tail.project(Family::Call).eq([&b]));
    assert!(tail.project(Family::Regexp).eq([&a, &b]));
    assert!(tail.into_paths().eq([a, b]));
}

#[test]
fn every_projection_keeps_unknown_dependencies() {
    use super::library::{ADD, COUNTED_STEP, JUMP_FALSE_NF, LT, MOVE, NOT, POLL_COUNT};
    let selection = Selection::new(&mut Sources::new());
    let paths = projection_paths();
    let all = BTreeSet::from(paths.clone());
    let (common, tail) = selection.split(all.clone());
    assert!(common.contains(&paths[7]));
    let check = |family, indices: &[usize]| {
        let expected: BTreeSet<_> = indices.iter().map(|&i| &paths[i]).chain([&paths[7]]).collect();
        let projected: BTreeSet<_> = common.iter().chain(tail.project(family)).collect();
        assert_eq!(projected, expected);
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
        let projected: BTreeSet<_> = common.iter().chain(tail.project(family)).collect();
        assert_eq!(projected, all.iter().collect());
    }
}

#[cfg(test)]
fn check_bindings(families: &[(Family, &[PathBuf])]) {
    let selection = Selection::new(&mut Sources::new());
    let all = families.iter().flat_map(|(_, files)| files.iter().cloned()).collect();
    let (common, tail) = selection.split(all);
    assert!(common.is_empty());
    for &(family, files) in families {
        assert_eq!(tail.selected(family), files.iter().collect());
    }
    let mixed = families.iter().map(|&(family, _)| family).reduce(Family::join).unwrap();
    assert_eq!(tail.selected(mixed), tail.paths());
    assert!(tail.selected(Family::Call).is_empty());
}

#[test]
fn stencil_bindings_follow_their_family() {
    use super::library::{ADD, FIELD_ROW, STAGED_FIRST};
    let root = manifest_dir().join(SOURCE);
    let rows = bindings(&root);
    let heap = [
        rows.join("heap.rs"), rows.join("environment.rs"), rows.join("keys.rs"),
        rows.join("property.rs"), root.with_file_name("places_property.rs"),
        root.with_file_name("places_environment.rs"), root.with_file_name("places_names.rs"),
    ];
    let numeric = [root.with_file_name("numeric/arith.rs")];
    let staged = [rows.join("values.rs"), root.with_file_name("staged_rows.rs")];
    check_bindings(&[
        (Family::number(ADD), &numeric),
        (Family::heap(FIELD_ROW), &heap),
        (Family::heap(STAGED_FIRST), &staged),
    ]);
}

#[test]
fn indexed_bindings_share_places_but_only_select_their_own_step() {
    use super::library::{ADD, APPEND_ROW, TYPED_INDEX_ROW, TYPED_STORE_ROW};
    let root = manifest_dir().join(SOURCE);
    let rows = bindings(&root);
    let places = ["places_view.rs", "places_heap.rs"].map(|file| root.with_file_name(file));
    let with = |file: &str| [places.as_slice(), &[root.with_file_name(file)]].concat();
    let mut reads = with("element_rows.rs");
    reads.push(rows.join("element_read.rs"));
    let mut stores = with("element_store_rows.rs");
    stores.push(rows.join("element_write.rs"));
    let arrays = with("array_rows.rs");
    check_bindings(&[
        (Family::number(ADD), &[]),
        (Family::heap(TYPED_INDEX_ROW), &reads),
        (Family::heap(TYPED_STORE_ROW), &stores),
        (Family::heap(APPEND_ROW), &arrays),
    ]);
}

#[test]
fn dispatch_tracks_heap_and_staged_but_row_composition_is_shared() {
    use super::library::{ADD, APPEND_ROW, FIELD_ROW, STAGED_FIRST, TYPED_INDEX_ROW};
    let selection = Selection::new(&mut Sources::new());
    let staged = manifest_dir().join(SOURCE).with_file_name(STAGED);
    let row = staged.join("row.rs");
    let files = [
        "steps.rs", "steps/rows.rs", "steps/locals.rs", "control.rs", "delete.rs", "heap.rs", "heap/arrays.rs",
    ].map(|file| staged.join(file));
    let (common, tail) = selection.split(files.into_iter().chain([row.clone()]).collect());
    assert_eq!(common, BTreeSet::from([row]));
    let pure = Family::number(ADD).join(Family::heap(TYPED_INDEX_ROW));
    assert!(tail.selected(pure).is_empty());
    let arrays = Family::heap(APPEND_ROW);
    let heap = [staged.join("heap.rs"), staged.join("heap/arrays.rs")];
    assert_eq!(tail.selected(arrays), heap.iter().collect());
    for family in [Family::heap(FIELD_ROW), Family::heap(STAGED_FIRST)] {
        for shard in [family, family.join(pure)] {
            assert_eq!(tail.selected(shard), tail.paths());
        }
    }
}

#[test]
fn unknown_alternative_keeps_all_inputs() {
    let condition = syn::parse_quote!(any(stencil_family = "heap", stencil_family = "future"));
    assert_eq!(Gate::parse(condition), None);
}

#[test]
fn staged_helpers_follow_their_consuming_rows() {
    use super::library::{ADD, FIELD_ROW, POLL_COUNT};
    let selection = Selection::new(&mut Sources::new());
    let staged = manifest_dir().join(SOURCE).with_file_name(STAGED);
    let heap = ["bump.rs", "parse_int.rs"].map(|file| staged.join(file));
    let poll = staged.join("poll.rs");
    let files = heap.iter().cloned().chain([poll.clone()]).collect();
    let (common, tail) = selection.split(files);
    assert!(common.is_empty());
    let control = Family::number(POLL_COUNT);
    let field = Family::heap(FIELD_ROW);
    assert!(tail.selected(Family::number(ADD)).is_empty());
    assert_eq!(tail.selected(control), BTreeSet::from([&poll]));
    assert_eq!(tail.selected(field), heap.iter().collect());
    assert_eq!(tail.selected(field.join(control)), tail.paths());
}

#[test]
fn number_proofs_follow_the_consuming_rows() {
    use super::library::{ADD, AND, FIELD_ROW, LT, MOVE, REM, STAGED_FIRST};
    let selection = Selection::new(&mut Sources::new());
    let proof = manifest_dir().join(SOURCE).with_file_name("places_number.rs");
    let (common, tail) = selection.split(BTreeSet::from([proof.clone()]));
    assert!(common.is_empty());
    let reads = |family| tail.selected(family).contains(&proof);
    let fields = Family::heap(FIELD_ROW);
    assert!(!reads(fields));
    assert!(!reads(Family::number(MOVE)));
    assert!(reads(Family::heap(STAGED_FIRST)));
    for kind in [ADD, AND, LT, REM] {
        let number = Family::number(kind);
        assert!(reads(number));
        assert!(reads(fields.join(number)));
    }
}

#[test]
fn cache_rows_share_the_chain_and_project_receiver_proofs() {
    use super::library::{ADD, FIELD_ROW, IC_GET_ROW, IC_SET_ROW, IC_KNOWN_SET_ROW};
    let selection = Selection::new(&mut Sources::new());
    let root = manifest_dir().join(SOURCE);
    let [ic, set, known, chain, frame, site] = [
        "ic_rows.rs", "ic_store_rows.rs", "known_rows.rs", "ic_chain.rs", "places_property.rs", "site_rows.rs",
    ].map(|file| root.with_file_name(file));
    let flat = root.with_file_name(STAGED).join("ic_flat.rs");
    let proof = bindings(&root).join("known.rs");
    let store = bindings(&root).join("property_ic.rs");
    let paths = [&ic, &set, &known, &chain, &frame, &site, &flat, &proof, &store];
    let (common, tail) = selection.split(paths.into_iter().cloned().collect());
    assert!(common.is_empty());
    let other = Family::number(ADD);
    let cache = Family::heap(IC_GET_ROW);
    let direct = Family::heap(IC_KNOWN_SET_ROW);
    let field = Family::heap(FIELD_ROW);
    let project = |family| tail.selected(other.join(family));
    assert!(project(other).is_empty());
    assert_eq!(project(cache), BTreeSet::from([&ic, &frame, &chain]));
    assert_eq!(project(Family::heap(IC_SET_ROW)), BTreeSet::from([&set, &frame, &chain, &store]));
    assert_eq!(project(field), BTreeSet::from([&site, &frame]));
    assert_eq!(project(direct), BTreeSet::from([&known, &frame, &chain, &flat, &proof]));
    assert_eq!(project(cache.join(Family::heap(IC_SET_ROW)).join(field).join(direct)), tail.paths());
}

#[test]
fn module_projection_preserves_external_declarations_and_their_attributes() {
    let declarations = quote::quote! {
        #[cfg(stencil_family = "ic")]
        #[path = "sub/{x};.rs"]
        pub(crate) mod external;
        #[cfg(stencil_family = "heap")]
        modules!(one, two);
    };
    let source = quote::quote! {
        #[cfg(stencil_family = "known")]
        mod inline { mod hidden; }
        fn other() { modules!(hidden); }
        const TEXT: &str = "mod fake;";
        macro_rules! define { () => { mod generated; } }
        #declarations
        unrelated!(mod hidden;);
        use nested::{one, two};
    };
    assert_eq!(module_items(source).to_string(), declarations.to_string());
}
