use super::*;

#[test]
fn staged_helpers_follow_their_consuming_rows() {
    use super::super::library::{
        ADD, APPEND_ROW, FIELD_ROW, POLL_COUNT, TYPED_INDEX_ROW, TYPED_STORE_ROW,
    };
    let selection = Selection::new(&mut Sources::new());
    let staged = manifest_dir().join(SOURCE).with_file_name(STAGED);
    let heap = ["bump.rs", "parse_int.rs"].map(|file| staged.join(file));
    let poll = staged.join("poll.rs");
    let typed_view = staged.join("typed_view.rs");
    let files = heap
        .iter()
        .cloned()
        .chain([poll.clone(), typed_view.clone()])
        .collect();
    let (common, tail) = selection.split(files);
    assert!(common.is_empty());
    let control = Family::number(POLL_COUNT);
    let field = Family::heap(FIELD_ROW);
    assert!(tail.selected(Family::number(ADD)).is_empty());
    assert_eq!(tail.selected(control), BTreeSet::from([&poll]));
    assert_eq!(tail.selected(field), heap.iter().collect());
    assert_eq!(
        tail.selected(field.join(control)),
        heap.iter().chain([&poll]).collect()
    );
    for row in [TYPED_INDEX_ROW, TYPED_STORE_ROW, APPEND_ROW] {
        let typed = Family::heap(row);
        assert!(tail.selected(typed).contains(&typed_view));
        assert!(
            tail.selected(Family::number(ADD).join(typed))
                .contains(&typed_view)
        );
        assert_eq!(tail.selected(field.join(control).join(typed)), tail.paths());
    }
}

#[test]
fn fixed_gates_and_fixed_wasm_behavior() {
    assert_eq!(Gate::parse(syn::parse_quote!(fixed_rows)), Some(Gate::fixed()));
    assert_eq!(Gate::parse(syn::parse_quote!(all(fixed_rows))), Some(Gate::fixed()));
    assert_eq!(
        Gate::parse(syn::parse_quote!(any(fixed_rows, stencil_family = "wasm"))),
        Some(Gate::fixed()),
    );
}

#[test]
fn fixed_and_call_gates_compose() {
    assert_eq!(
        Gate::parse(syn::parse_quote!(stencil_family = "call")),
        Some(Gate::call()),
    );
    let fixed_or_call = Gate::parse(syn::parse_quote!(any(fixed_rows, stencil_family = "call")))
        .unwrap();
    assert!(fixed_or_call.enabled(Family::Fixed));
    assert!(fixed_or_call.enabled(Family::Call));
}

#[test]
fn gates_union_call_heap_and_fixed_heap_alternatives() {
    use super::super::library::{ADD, FIELD_ROW};
    let call_or_heap = Gate::parse(syn::parse_quote!(any(
        stencil_family = "call",
        stencil_family = "heap"
    )))
    .unwrap();
    assert!(call_or_heap.enabled(Family::Call));
    assert!(!call_or_heap.enabled(Family::Fixed));
    let heap = Family::heap(FIELD_ROW);
    assert!(call_or_heap.enabled(heap));
    assert!(call_or_heap.enabled(heap.join(Family::number(ADD))));
    assert_eq!(
        call_or_heap,
        Gate::parse(syn::parse_quote!(any(
            stencil_family = "heap",
            stencil_family = "call"
        )))
        .unwrap(),
    );
    let fixed_or_heap =
        Gate::parse(syn::parse_quote!(any(fixed_rows, stencil_family = "heap"))).unwrap();
    assert!(fixed_or_heap.enabled(Family::Fixed));
    assert!(fixed_or_heap.enabled(heap));
    assert!(fixed_or_heap.enabled(heap.join(Family::number(ADD))));
    assert!(!fixed_or_heap.enabled(Family::Call));
}

#[test]
fn element_gates_are_dynamic_and_unknown_alternatives_stay_unclassified() {
    use super::super::library::TYPED_INDEX_ROW;
    let element_or_call = Gate::parse(syn::parse_quote!(any(
        stencil_family = "element",
        stencil_family = "call"
    )))
    .unwrap();
    assert!(element_or_call.enabled(Family::heap(TYPED_INDEX_ROW)));
    assert!(element_or_call.enabled(Family::Call));
    assert!(!element_or_call.enabled(Family::Fixed));
    assert_eq!(
        Gate::parse(syn::parse_quote!(any(
            stencil_family = "call",
            stencil_family = "future"
        ))),
        None,
    );
}

#[test]
fn number_proofs_follow_the_consuming_rows() {
    use super::super::library::{ADD, AND, FIELD_ROW, LT, MOVE, REM, STAGED_FIRST};
    let selection = Selection::new(&mut Sources::new());
    let proof = manifest_dir()
        .join(SOURCE)
        .with_file_name("places_number.rs");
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

fn cache_paths() -> [PathBuf; 9] {
    let root = manifest_dir().join(SOURCE);
    let [ic, set, known, chain, frame, site] = [
        "ic_rows.rs",
        "ic_store_rows.rs",
        "known_rows.rs",
        "ic_chain.rs",
        "places_property.rs",
        "site_rows.rs",
    ]
    .map(|file| root.with_file_name(file));
    [
        ic,
        set,
        known,
        chain,
        frame,
        site,
        root.with_file_name(STAGED).join("ic_flat.rs"),
        bindings(&root).join("known.rs"),
        bindings(&root).join("property_ic.rs"),
    ]
}

#[test]
fn cache_read_rows_share_the_chain_and_project_receiver_proofs() {
    use super::super::library::{ADD, IC_GET_ROW, IC_KNOWN_SET_ROW};
    let selection = Selection::new(&mut Sources::new());
    let [ic, _, known, chain, frame, _, flat, proof, _] = cache_paths();
    let paths = [&ic, &known, &chain, &frame, &flat, &proof];
    let (common, tail) = selection.split(paths.into_iter().cloned().collect());
    assert!(common.is_empty());
    let other = Family::number(ADD);
    let project = |family| tail.selected(other.join(family));
    assert!(project(other).is_empty());
    assert_eq!(project(Family::heap(IC_GET_ROW)), BTreeSet::from([&ic, &frame, &chain]));
    assert_eq!(
        project(Family::heap(IC_KNOWN_SET_ROW)),
        BTreeSet::from([&known, &frame, &chain, &flat, &proof])
    );
}

#[test]
fn cache_store_and_field_rows_share_the_chain() {
    use super::super::library::{ADD, FIELD_ROW, IC_SET_ROW};
    let selection = Selection::new(&mut Sources::new());
    let [_, set, _, chain, frame, site, _, _, store] = cache_paths();
    let paths = [&set, &chain, &frame, &site, &store];
    let (common, tail) = selection.split(paths.into_iter().cloned().collect());
    assert!(common.is_empty());
    let other = Family::number(ADD);
    let project = |family| tail.selected(other.join(family));
    assert_eq!(
        project(Family::heap(IC_SET_ROW)),
        BTreeSet::from([&set, &frame, &chain, &store])
    );
    assert_eq!(project(Family::heap(FIELD_ROW)), BTreeSet::from([&site, &frame]));
}

#[test]
fn combined_cache_rows_project_the_full_input_set() {
    use super::super::library::{ADD, FIELD_ROW, IC_GET_ROW, IC_KNOWN_SET_ROW, IC_SET_ROW};
    let selection = Selection::new(&mut Sources::new());
    let (common, tail) = selection.split(cache_paths().into_iter().collect());
    assert!(common.is_empty());
    let combined = Family::number(ADD)
        .join(Family::heap(IC_GET_ROW))
        .join(Family::heap(IC_SET_ROW))
        .join(Family::heap(FIELD_ROW))
        .join(Family::heap(IC_KNOWN_SET_ROW));
    assert_eq!(tail.selected(combined), tail.paths());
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

#[test]
fn name_implementation_follows_heap_and_staged_rows() {
    use super::super::library::{ADD, FIELD_ROW, STAGED_FIRST};
    let selection = Selection::new(&mut Sources::new());
    let staged = manifest_dir().join(SOURCE).with_file_name(STAGED);
    let types = staged.join("names/types.rs");
    let names = staged.join("names.rs");
    let environment = staged.join("environment.rs");
    let captures = staged.join("captures.rs");
    let globals = staged.join("names/globals.rs");
    let locals = staged.join("names/locals.rs");
    let routes = staged.join("names/routes.rs");
    let inputs = BTreeSet::from([
        types.clone(),
        names.clone(),
        environment.clone(),
        captures.clone(),
        globals.clone(),
        locals.clone(),
        routes.clone(),
    ]);
    let (common, tail) = selection.split(inputs);
    assert_eq!(common, BTreeSet::from([types]));
    let implementation =
        BTreeSet::from([&names, &environment, &captures, &globals, &locals, &routes]);
    assert!(tail.selected(Family::number(ADD)).is_empty());
    for family in [Family::heap(FIELD_ROW), Family::heap(STAGED_FIRST)] {
        assert_eq!(tail.selected(family), implementation);
    }
    assert_eq!(
        tail.selected(Family::number(ADD).join(Family::heap(FIELD_ROW))),
        implementation,
    );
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
    let fixed_or_call = Gate::parse(syn::parse_quote!(any(fixed_rows, stencil_family = "call"))).unwrap();
    let selection = Selection(vec![
        (fixed_or_call, a.clone()),
        (Gate::fixed(), a.clone()),
        (fixed_or_call, b.clone()),
    ]);
    let (common, tail) = selection.split(BTreeSet::from([b.clone(), a.clone()]));
    assert!(common.is_empty());
    assert!(tail.project(Family::Fixed).eq([&a, &b]));
    assert!(tail.project(Family::Call).eq([&b]));
    assert!(tail.project(Family::Regexp).eq([&a, &b]));
    assert!(tail.into_paths().eq([a, b]));
}

#[test]
fn malformed_module_rolls_back_streamed_declarations() {
    let source = concat!(
        "#![allow(dead_code)] ",
        "#[cfg(stencil_family = \"heap\")] mod valid; ",
        "mod = broken;",
    );
    let tokens: proc_macro2::TokenStream = source.parse().unwrap();
    let mut visited = 0;
    assert!(!visit_items(module_items(tokens.clone()), |_| visited += 1));
    assert_eq!(visited, 1);
    let mut selection = Selection::default();
    selection.append(Path::new("rows.rs"), None, module_items(tokens));
    assert!(selection.0.is_empty());
}

#[test]
fn every_projection_keeps_unknown_dependencies() {
    use super::super::library::{ADD, COUNTED_STEP, JUMP_FALSE_NF, LT, MOVE, NOT, POLL_COUNT};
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
    check(Family::Fixed, &[0, 5, 6]);
    check(Family::Call, &[1, 5, 6, 9]);
    let fields = Family::heap(super::super::library::FIELD_ROW);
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
    use super::super::library::{ADD, FIELD_ROW, STAGED_FIRST};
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
    use super::super::library::{ADD, APPEND_ROW, TYPED_INDEX_ROW, TYPED_STORE_ROW};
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
    use super::super::library::{ADD, APPEND_ROW, FIELD_ROW, STAGED_FIRST, TYPED_INDEX_ROW};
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
