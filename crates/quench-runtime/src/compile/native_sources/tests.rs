use super::*;

#[test]
fn configured_global_script_graph_is_transitive_and_defers_syntax_errors() {
    for specialized in [false, true] {
        let mut compiler = NativeJsCompiler::new(specialized)
            .with_function_source_discovery()
            .with_global_script_source_discovery("host", "runScript");
        let nested = "host.runScript('41 + 1;'); Function('return 7;');";
        let source = format!(
            "host.runScript({nested:?}); host.runScript('let invalid = ;'); function later() {{ host.runScript('void 2;'); }} {{ const host = {{}}; host.runScript('shadowed'); }}"
        );
        let entry = compiler
            .compile_script(&source, "entry.js", Default::default())
            .unwrap();
        let requests = compiler.compile_discovered_sources().unwrap();
        assert_eq!(requests.len(), 5);
        for source in [nested, "41 + 1;", "void 2;"] {
            assert!(matches!(
                requests.get(&NativeSourceKey::global_script(specialized, source)),
                Some(NativeSourceCompilation::Program(_))
            ));
        }
        assert!(matches!(
            requests.get(&NativeSourceKey::global_script(
                specialized,
                "let invalid = ;"
            )),
            Some(NativeSourceCompilation::SyntaxError(_))
        ));
        assert!(
            requests.contains_key(&NativeSourceKey::function_constructor(
                specialized,
                DynamicFunctionKind::Ordinary,
                "",
                "return 7;"
            ))
        );
        compiler.finish(entry).unwrap();
    }
}

#[test]
fn source_units_share_ids_and_entry_seeds_names_from_later_units() {
    let mut compiler = NativeJsCompiler::new(true);
    let options = HostScriptOptions::default();
    let first = compiler
        .compile_script("globalThis.first = 1;", "first.js", options)
        .unwrap();
    let second = compiler
        .compile_script(
            "globalThis.second = globalThis.first;",
            "second.js",
            options,
        )
        .unwrap();
    assert!(first.atoms.len() < second.atoms.len());
    assert!(
        first
            .atoms
            .iter()
            .zip(second.atoms.iter())
            .all(|(a, b)| a == b)
    );
    let entry = compiler.finish(first).unwrap();
    assert_eq!(
        entry.atoms.iter().collect::<Vec<_>>(),
        second.atoms.iter().collect::<Vec<_>>()
    );
    entry.validate().unwrap();
    second.validate().unwrap();
}

#[test]
fn discovered_function_graph_is_deduplicated_and_defers_invalid_source() {
    let mut compiler = NativeJsCompiler::new(false).with_function_source_discovery();
    let entry = compiler
        .compile_script(
            r#"
            Function("return Function('return 42;');");
            Function("return Function('return 42;');");
            if (false) Function('let invalid = ;');
            if (false) Function("Function('void 1;'); let invalid = ;");
        "#,
            "entry.js",
            Default::default(),
        )
        .unwrap();
    let sources = compiler.compile_function_sources().unwrap();
    assert_eq!(
        sources
            .values()
            .filter(|source| matches!(source, NativeSourceCompilation::Program(_)))
            .count(),
        2
    );
    assert_eq!(
        sources
            .values()
            .filter(|source| matches!(source, NativeSourceCompilation::SyntaxError(_)))
            .count(),
        2
    );
    assert!(
        !sources.contains_key(&NativeSourceKey::function_constructor(
            false,
            DynamicFunctionKind::Ordinary,
            "",
            "void 1;"
        ))
    );
    let entry = compiler.finish(entry).unwrap();
    assert_discovered_programs_share_entry_atoms(&sources, &entry);
}

fn assert_discovered_programs_share_entry_atoms(
    sources: &BTreeMap<NativeSourceKey, NativeSourceCompilation>,
    entry: &ResidualProgram,
) {
    for source in sources.values() {
        if let NativeSourceCompilation::Program(program) = source {
            assert!(
                program
                    .atoms
                    .iter()
                    .zip(entry.atoms.iter())
                    .all(|(a, b)| a == b)
            );
            program.validate().unwrap();
        }
    }
}

#[test]
fn namespace_sealing_requires_discovered_obligations_and_failed_parses_add_none() {
    let mut compiler = NativeJsCompiler::new(false).with_function_source_discovery();
    let entry = compiler
        .compile_script("Function('return 42;');", "entry.js", Default::default())
        .unwrap();
    assert!(
        compiler
            .with_function_source_discovery()
            .finish(entry)
            .unwrap_err()
            .contains("obligations")
    );
    let mut compiler = NativeJsCompiler::new(false).with_function_source_discovery();
    let entry = compiler
        .compile_script("", "entry.js", Default::default())
        .unwrap();
    assert!(
        compiler
            .compile_script(
                "Function('return 1;'); const invalid = ;",
                "invalid.js",
                Default::default()
            )
            .is_err()
    );
    assert!(compiler.compile_function_sources().unwrap().is_empty());
    compiler.finish(entry).unwrap();
}

#[test]
fn failed_function_graph_compilation_keeps_all_obligations_pending() {
    let mut compiler = NativeJsCompiler::new(true).with_function_source_discovery();
    let entry = compiler
        .compile_script("Function('return 42;');", "entry.js", Default::default())
        .unwrap();
    let valid = NativeSourceKey::function_constructor(
        true,
        DynamicFunctionKind::Ordinary,
        "",
        "return 42;",
    );
    let incompatible = NativeSourceKey::function_constructor(
        false,
        DynamicFunctionKind::Ordinary,
        "",
        "return 0;",
    );
    compiler
        .source_requests
        .as_mut()
        .unwrap()
        .get_mut()
        .insert(incompatible.clone());
    assert!(compiler.compile_function_sources().is_err());
    {
        let pending = compiler.source_requests.as_ref().unwrap().borrow();
        assert!(pending.contains(&valid) && pending.contains(&incompatible));
    }
    assert!(compiler.finish(entry).unwrap_err().contains("obligations"));
}

#[test]
fn sealing_rejects_an_independently_compiled_entry() {
    let entry = Engine::specialize("", "foreign.js").unwrap();
    assert!(NativeJsCompiler::new(true).finish(entry).is_err());
}
