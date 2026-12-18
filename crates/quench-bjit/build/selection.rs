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
                        .map(|id| (gate.clone(), path.with_file_name(format!("{id}.rs")))),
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

#[cfg(test)]
fn check_bindings(families: &[(Family, &[PathBuf])]) {
    let selection = Selection::new(&mut Sources::new());
    let all = families.iter().flat_map(|(_, files)| files.iter().cloned()).collect();
    let (common, tail) = selection.split(all);
    assert!(common.is_empty());
    for &(family, files) in families {
        assert_eq!(selection.project(family, &tail), files.iter().collect());
    }
    let mixed = families.iter().map(|&(family, _)| family).reduce(Family::join).unwrap();
    assert_eq!(selection.project(mixed, &tail), tail.iter().collect());
    assert!(selection.project(Family::Call, &tail).is_empty());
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
    assert!(selection.project(pure, &tail).is_empty());
    let arrays = Family::heap(APPEND_ROW);
    let heap = [staged.join("heap.rs"), staged.join("heap/arrays.rs")];
    assert_eq!(selection.project(arrays, &tail), heap.iter().collect());
    for family in [Family::heap(FIELD_ROW), Family::heap(STAGED_FIRST)] {
        for shard in [family, family.join(pure)] {
            assert_eq!(selection.project(shard, &tail), tail.iter().collect());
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
    assert!(selection.project(Family::number(ADD), &tail).is_empty());
    assert_eq!(selection.project(control, &tail), BTreeSet::from([&poll]));
    assert_eq!(selection.project(field, &tail), heap.iter().collect());
    assert_eq!(selection.project(field.join(control), &tail), tail.iter().collect());
}

#[test]
fn number_proofs_follow_the_consuming_rows() {
    use super::library::{ADD, AND, FIELD_ROW, LT, MOVE, REM, STAGED_FIRST};
    let selection = Selection::new(&mut Sources::new());
    let proof = manifest_dir().join(SOURCE).with_file_name("places_number.rs");
    let (common, tail) = selection.split(BTreeSet::from([proof.clone()]));
    assert!(common.is_empty());
    let reads = |family| selection.project(family, &tail).contains(&proof);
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
    use super::library::{ADD, FIELD_ROW, IC_GET_ROW, IC_KNOWN_SET_ROW};
    let selection = Selection::new(&mut Sources::new());
    let root = manifest_dir().join(SOURCE);
    let [ic, known, chain, frame, site] = [
        "ic_rows.rs", "known_rows.rs", "ic_chain.rs", "places_property.rs", "site_rows.rs",
    ].map(|file| root.with_file_name(file));
    let flat = root.with_file_name(STAGED).join("ic_flat.rs");
    let proof = bindings(&root).join("known.rs");
    let paths = [&ic, &known, &chain, &frame, &site, &flat, &proof];
    let (common, tail) = selection.split(paths.into_iter().cloned().collect());
    assert!(common.is_empty());
    let other = Family::number(ADD);
    let cache = Family::heap(IC_GET_ROW);
    let direct = Family::heap(IC_KNOWN_SET_ROW);
    let field = Family::heap(FIELD_ROW);
    let project = |family| selection.project(other.join(family), &tail);
    assert!(project(other).is_empty());
    assert_eq!(project(cache), BTreeSet::from([&ic, &frame, &chain]));
    assert_eq!(project(field), BTreeSet::from([&site, &frame]));
    assert_eq!(project(direct), BTreeSet::from([&known, &frame, &chain, &flat, &proof]));
    assert_eq!(project(cache.join(field).join(direct)), tail.iter().collect());
}
