use super::*;

fn file(
    requests: &[u32],
    imports: Vec<LinkedImport>,
    exports: &[(&str, u16)],
    reexports: Vec<LinkedReexport>,
) -> LinkedFile {
    LinkedFile {
        requests: requests.to_vec(),
        imports,
        exports: exports
            .iter()
            .map(|(name, slot)| ((*name).to_owned(), *slot))
            .collect(),
        reexports,
    }
}

fn named(slot: u16, request: u32, imported: &str) -> LinkedImport {
    LinkedImport {
        slot,
        request,
        imported: ImportedName::Named(imported.to_owned()),
    }
}

fn named_reexport(request: u32, imported: &str, exported: &str) -> LinkedReexport {
    LinkedReexport::Named {
        request,
        imported: imported.to_owned(),
        exported: exported.to_owned(),
    }
}

fn star(request: u32) -> LinkedReexport {
    LinkedReexport::Star { request }
}

#[test]
fn import_links_to_the_exporter_slot() {
    let files = [
        file(&[1], vec![named(2, 0, "x")], &[], Vec::new()),
        file(&[], Vec::new(), &[("x", 5)], Vec::new()),
    ];
    let links = ModuleLinks::of(&files).expect("links");
    assert_eq!(links.cell(0, 2), (1, 5));
    assert_eq!(links.cell(0, 3), (0, 3));
    assert_eq!(links.cell(1, 5), (1, 5));
}

#[test]
fn named_reexport_is_followed_to_its_definition() {
    let files = [
        file(&[1], vec![named(0, 0, "y")], &[], Vec::new()),
        file(&[2], Vec::new(), &[], vec![named_reexport(0, "x", "y")]),
        file(&[], Vec::new(), &[("x", 7)], Vec::new()),
    ];
    let links = ModuleLinks::of(&files).expect("links");
    assert_eq!(links.cell(0, 0), (2, 7));
}

#[test]
fn star_reexports_agreeing_on_one_cell_link() {
    let files = [
        file(&[1], vec![named(0, 0, "z")], &[], Vec::new()),
        file(&[2, 3], Vec::new(), &[], vec![star(0), star(1)]),
        file(&[], Vec::new(), &[("z", 4)], Vec::new()),
        file(&[2], Vec::new(), &[], vec![star(0)]),
    ];
    let links = ModuleLinks::of(&files).expect("links");
    assert_eq!(links.cell(0, 0), (2, 4));
}

#[test]
fn star_reexports_binding_different_cells_are_ambiguous() {
    let files = [
        file(&[1], vec![named(0, 0, "z")], &[], Vec::new()),
        file(&[2, 3], Vec::new(), &[], vec![star(0), star(1)]),
        file(&[], Vec::new(), &[("z", 4)], Vec::new()),
        file(&[], Vec::new(), &[("z", 4)], Vec::new()),
    ];
    assert_eq!(
        ModuleLinks::of(&files),
        Err(LinkGap::AmbiguousExport {
            file: 1,
            name: "z".to_owned()
        })
    );
}

#[test]
fn default_is_not_provided_by_a_star_reexport() {
    let files = [
        file(&[1], vec![named(0, 0, "default")], &[], Vec::new()),
        file(&[2], Vec::new(), &[], vec![star(0)]),
        file(&[], Vec::new(), &[("default", 1)], Vec::new()),
    ];
    assert_eq!(
        ModuleLinks::of(&files),
        Err(LinkGap::MissingExport {
            file: 1,
            name: "default".to_owned()
        })
    );
}

#[test]
fn a_namespace_import_is_a_gap() {
    let import = LinkedImport {
        slot: 3,
        request: 0,
        imported: ImportedName::Namespace,
    };
    let files = [file(&[0], vec![import], &[], Vec::new())];
    assert_eq!(
        ModuleLinks::of(&files),
        Err(LinkGap::NamespaceImport { file: 0, slot: 3 })
    );
}

#[test]
fn a_namespace_reexport_is_a_gap() {
    let namespace = LinkedReexport::Namespace {
        exported: "ns".to_owned(),
    };
    let files = [
        file(&[1], vec![named(0, 0, "ns")], &[], Vec::new()),
        file(&[], Vec::new(), &[], vec![namespace]),
    ];
    assert_eq!(
        ModuleLinks::of(&files),
        Err(LinkGap::NamespaceReexport {
            file: 1,
            exported: "ns".to_owned()
        })
    );
}

#[test]
fn a_missing_export_is_a_gap() {
    let files = [
        file(&[1], vec![named(0, 0, "q")], &[], Vec::new()),
        file(&[], Vec::new(), &[("x", 0)], Vec::new()),
    ];
    assert_eq!(
        ModuleLinks::of(&files),
        Err(LinkGap::MissingExport {
            file: 1,
            name: "q".to_owned()
        })
    );
}

#[test]
fn a_reexport_cycle_binds_nothing() {
    let files = [
        file(&[1], Vec::new(), &[], vec![named_reexport(0, "x", "x")]),
        file(&[0], Vec::new(), &[], vec![named_reexport(0, "x", "x")]),
        file(&[0], vec![named(0, 0, "x")], &[], Vec::new()),
    ];
    assert_eq!(
        ModuleLinks::of(&files),
        Err(LinkGap::MissingExport {
            file: 0,
            name: "x".to_owned()
        })
    );
}

#[test]
fn a_request_naming_no_file_is_a_gap() {
    let files = [file(&[9], vec![named(0, 0, "x")], &[], Vec::new())];
    assert_eq!(
        ModuleLinks::of(&files),
        Err(LinkGap::UnresolvedRequest {
            file: 0,
            request: 0
        })
    );
}

#[test]
fn an_import_is_seeded_with_its_exporter_cell() {
    let files = [
        file(&[1], vec![named(2, 0, "x"), named(3, 0, "y")], &[], Vec::new()),
        file(&[], Vec::new(), &[("x", 5), ("y", 6)], Vec::new()),
    ];
    let links = ModuleLinks::of(&files).expect("links");
    let exported = ExportedCells {
        cells: vec![
            ExportedCell { slot: 5, value: Slot::ANY, stored: true, function: None },
            ExportedCell { slot: 6, value: Slot::UNSET, stored: false, function: None },
        ],
    };
    let exporters = [ExportedCells::default(), exported];
    assert_eq!(
        seeds_from(&files[0], 0, &links, &exporters),
        vec![
            ModuleSeed { slot: 2, value: Slot::ANY, stored: true, function: None },
            ModuleSeed { slot: 3, value: Slot::UNSET, stored: false, function: None },
        ]
    );
}

#[test]
fn an_import_of_an_unsolved_exporter_is_seeded_unknown() {
    let files = [
        file(&[1], vec![named(2, 0, "x")], &[], Vec::new()),
        file(&[], Vec::new(), &[("x", 5)], Vec::new()),
    ];
    let links = ModuleLinks::of(&files).expect("links");
    assert_eq!(
        seeds_from(&files[0], 0, &links, &[]),
        vec![ModuleSeed { slot: 2, value: Slot::ANY, stored: false, function: None }]
    );
}
