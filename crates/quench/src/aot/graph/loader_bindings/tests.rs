    use crate::aot::{DependencyGraph, GraphRequirement, SourceManifest};
    use std::{fs, path::Path};

    fn fixture(
        name: &str,
        extension: &str,
        source: &str,
        check: impl FnOnce(&DependencyGraph, &Path),
    ) {
        let directory = std::env::temp_dir().join(format!(
            "quench-loader-provenance-{}-{name}-{extension}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let entry = directory.join(format!("entry.{extension}"));
        fs::write(&entry, source).unwrap();
        fs::write(directory.join("dependency.cjs"), "module.exports = 42;").unwrap();
        fs::write(directory.join("invalid.cjs"), "let invalid = ;").unwrap();
        let graph = SourceManifest::default().add_module_graph(&entry).unwrap();
        check(&graph, &entry.canonicalize().unwrap());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn loader_factory_aliases_preserve_runtime_provenance_through_false_ts_assertions() {
        let source = r#"
            import { createRequire as create } from 'node:module';
            const factory = create;
            let loader; loader = factory(import.meta.url);
            const again = loader;
            again.resolve('./dependency.cjs');
            again('./dependency.cjs');
            const mod = again('module');
            const other = mod.createRequire(import.meta.url);
            other('./dependency.cjs');
        "#;
        for extension in ["mjs", "mts"] {
            let source = if extension == "mts" {
                source.replace(
                    "const factory = create;",
                    "const factory = (create as unknown as () => string);",
                )
            } else {
                source.into()
            };
            fixture("factories", extension, &source, |graph, entry| {
                assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
                assert!(graph
                    .files
                    .contains_key(&entry.with_file_name("dependency.cjs")));
            });
        }
    }

    #[test]
    fn commonjs_loader_and_module_method_aliases_share_the_same_resolution() {
        fixture(
            "commonjs",
            "cjs",
            r#"
            const first = require;
            let second; second = first;
            second('./dependency.cjs');
            const method = module && module.require;
            const copy = method;
            copy.call(module, './dependency.cjs');
        "#,
            |graph, entry| {
                assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
                assert_eq!(graph.files.len(), 2);
                assert_eq!(
                    graph.resolutions[&(entry.to_owned(), "./dependency.cjs".into())],
                    entry.with_file_name("dependency.cjs")
                );
            },
        );
    }

    #[test]
    fn shadowed_names_and_asserted_functions_do_not_become_node_loaders() {
        fixture(
            "shadowed",
            "mts",
            r#"
            function local(require: any, module: any, createRequire: any) {
                const factory = createRequire;
                const loader = factory(import.meta.url);
                const method = module.require;
                require('./missing.cjs'); loader('./missing.cjs'); method.call(module, './missing.cjs');
            }
            const fake = (() => () => 42) as unknown as typeof import('node:module').createRequire;
            const loader = fake(import.meta.url);
            loader('./missing.cjs');
        "#,
            |graph, _| {
                assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
                assert_eq!(graph.files.len(), 1);
            },
        );
    }

    #[test]
    fn unknown_loader_bases_and_computed_requests_remain_explicit() {
        fixture("unknown-base", "mjs", "import { createRequire } from 'node:module'; const loader = createRequire(process.argv[2]); loader('./dependency.cjs');", |graph, _| {
            assert_eq!(graph.requirements.len(), 1);
            assert!(matches!(graph.requirements[0], GraphRequirement::DynamicRequire { .. }));
        });
        fixture(
            "computed",
            "cjs",
            "const loader = require; loader(process.argv[2]);",
            |graph, _| {
                assert_eq!(graph.requirements.len(), 1);
                assert!(matches!(
                    graph.requirements[0],
                    GraphRequirement::DynamicRequire { .. }
                ));
            },
        );
    }

    #[test]
    fn resolving_a_dependency_does_not_parse_or_archive_its_body() {
        fixture("resolve-only", "mjs", "import { createRequire as make } from 'module'; const loader = make(import.meta.url); export const path = loader.resolve('./invalid.cjs');", |graph, entry| {
            assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
            assert!(!graph.files.contains_key(&entry.with_file_name("invalid.cjs")));
            assert_eq!(graph.resolutions[&(entry.to_owned(), "./invalid.cjs".into())], entry.with_file_name("invalid.cjs"));
        });
    }
    #[test]
    fn truthy_module_guards_do_not_turn_loaded_export_values_into_loaders() {
        for extension in ["cjs", "cts"] {
            fixture(
                "truthy-module",
                extension,
                r#"
                const record = typeof module === 'object' && module && !module.nodeType && module;
                const types = record && record.require && record.require('node:util').types;
                if (types) types.isTypedArray(new Uint8Array());
                const loader = require;
                loader && loader('./dependency.cjs');
                const result = loader && loader('./dependency.cjs');
                if (result) console.log(result);
            "#,
                |graph, _| {
                    assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
                    assert!(graph.builtins.contains("node:util"));
                    assert_eq!(graph.files.len(), 2);
                },
            );
        }
    }
    #[test]
    fn logical_or_can_return_a_loader_and_keeps_its_escape_requirement() {
        fixture(
            "logical-or-escape",
            "cjs",
            "const loader = require; module.exports = loader || (() => 42);",
            |graph, _| {
                assert_eq!(graph.requirements.len(), 1);
                assert!(matches!(
                    graph.requirements[0],
                    GraphRequirement::DynamicRequire { .. }
                ));
            },
        );
    }
