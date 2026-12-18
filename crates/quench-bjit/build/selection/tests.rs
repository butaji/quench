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

#[test]
fn cache_rows_share_the_chain_and_project_receiver_proofs() {
    use super::super::library::{ADD, FIELD_ROW, IC_GET_ROW, IC_KNOWN_SET_ROW, IC_SET_ROW};
    let selection = Selection::new(&mut Sources::new());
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
    let flat = root.with_file_name(STAGED).join("ic_flat.rs");
    let proof = bindings(&root).join("known.rs");
    let store = bindings(&root).join("property_ic.rs");
    let paths = [
        &ic, &set, &known, &chain, &frame, &site, &flat, &proof, &store,
    ];
    let (common, tail) = selection.split(paths.into_iter().cloned().collect());
    assert!(common.is_empty());
    let other = Family::number(ADD);
    let cache = Family::heap(IC_GET_ROW);
    let direct = Family::heap(IC_KNOWN_SET_ROW);
    let field = Family::heap(FIELD_ROW);
    let project = |family| tail.selected(other.join(family));
    assert!(project(other).is_empty());
    assert_eq!(project(cache), BTreeSet::from([&ic, &frame, &chain]));
    assert_eq!(
        project(Family::heap(IC_SET_ROW)),
        BTreeSet::from([&set, &frame, &chain, &store])
    );
    assert_eq!(project(field), BTreeSet::from([&site, &frame]));
    assert_eq!(
        project(direct),
        BTreeSet::from([&known, &frame, &chain, &flat, &proof])
    );
    assert_eq!(
        project(
            cache
                .join(Family::heap(IC_SET_ROW))
                .join(field)
                .join(direct)
        ),
        tail.paths()
    );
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
