use super::*;

#[test]
fn local_names_and_typescript_assertions_do_not_create_host_global_demands() {
    let directory = std::env::temp_dir().join(format!(
        "quench-shadowed-global-exports-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("entry.cts");
    fs::write(&entry, "function read(performance: unknown, console: unknown, Blob: unknown) { return [performance as Performance, console as Console, Blob as typeof globalThis.Blob]; }").unwrap();
    let graph = SourceManifest::default().add_module_graph(&entry).unwrap();
    assert!(graph.host_globals.is_empty(), "{:?}", graph.host_globals);
    assert!(!graph.builtins.contains("node:console"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn type_queries_and_asserted_local_global_objects_do_not_request_sdk_sources() {
    let directory = std::env::temp_dir().join(format!(
        "quench-type-only-sdk-demands-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("entry.cts");
    fs::write(&entry, r#"
            function typed(clock: typeof performance, encoder: typeof TextEncoder, loader: typeof require): typeof EventTarget { throw 1; }
            function local(globalThis: unknown) { return (globalThis as typeof globalThis).TextEncoder; }
        "#).unwrap();
    let graph = SourceManifest::default().add_module_graph(&entry).unwrap();
    assert!(graph.host_globals.is_empty(), "{:?}", graph.host_globals);
    assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn graph_tracks_global_eval_references_without_trusting_types_or_shadowed_names() {
    let directory =
        std::env::temp_dir().join(format!("quench-eval-demands-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("entry.cts");
    let dependency = directory.join("dependency.cjs");
    fs::write(&entry, "require('./dependency.cjs'); function local(eval: (x: string) => string) { return eval('x'); } type T = typeof eval;").unwrap();
    fs::write(
        &dependency,
        "const indirect = eval; globalThis.eval; globalThis['eval'];",
    )
    .unwrap();
    let graph = SourceManifest::default().add_module_graph(&entry).unwrap();
    assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
    assert_eq!(graph.dynamic_eval_sites.len(), 3);
    let dependency = dependency.canonicalize().unwrap();
    assert!(
        graph
            .dynamic_eval_sites
            .iter()
            .all(|(path, _)| path == &dependency),
        "{:?}",
        graph.dynamic_eval_sites
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn graph_uses_constructor_flow_for_dynamic_source_demands() {
    let directory =
        std::env::temp_dir().join(format!("quench-constructor-demands-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("entry.cts");
    fs::write(
        &entry,
        r#"
            const source = process.argv[2] as unknown as number;
            const ordinary = Function;
            const Async = (async function() {}).constructor;
            ordinary(source); new Function(source); Async(source);
            Function('return 42');
        "#,
    )
    .unwrap();
    let graph = SourceManifest::default().add_module_graph(&entry).unwrap();
    assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
    assert_eq!(
        graph.dynamic_function_sites.len(),
        3,
        "{:?}",
        graph.dynamic_function_sites
    );
    assert!(graph.dynamic_eval_sites.is_empty());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn graph_requires_dynamic_source_for_reflective_forms_only() {
    let directory =
        std::env::temp_dir().join(format!("quench-reflective-demands-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    for (source, requires) in [
        ("eval('1');", true),
        ("new Function('return 1');", true),
        ("const F = value.constructor; F(text);", true),
        // A computed read alone is an index (`SourceDemands::computed`), not a name the program proves dynamic;
        // only where it is called does it reach a constructor by a name the flow cannot follow.
        ("const key = text(); value[key];", false),
        ("const key = text(); value[key](text);", true),
        ("const o = { a: 1 }; o.a + o['b'] + [1][0];", false),
    ] {
        let entry = directory.join("entry.cjs");
        fs::write(&entry, source).unwrap();
        let graph = SourceManifest::default().add_module_graph(&entry).unwrap();
        assert_eq!(graph.requires_dynamic_source, requires, "{source}");
    }
    fs::remove_dir_all(directory).unwrap();
}
