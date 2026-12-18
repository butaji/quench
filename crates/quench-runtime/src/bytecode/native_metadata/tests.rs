use super::*;

#[test]
fn external_native_source_is_exact_static_and_sealed() {
    const SOURCE: &str = "function λ(value) { return value + 'λ'; }\nλ('source pool');";
    const OTHER: &str = "function λ(value) { return value + 'μ'; }\nλ('source pool');";
    let program = crate::Engine::specialize(SOURCE, "pooled.js").unwrap();
    let namespace = NativeProgramNamespace::from_entry(&program).unwrap();
    let included = namespace.encode(&program).unwrap();
    let external = namespace.encode_with_external_source(&program).unwrap();
    assert!(external.len() < included.len());
    assert!(
        !external
            .windows(SOURCE.len())
            .any(|bytes| bytes == SOURCE.as_bytes())
    );
    let decoded = namespace
        .decode_with_static_source(Rc::new(external.clone()), Some(SOURCE))
        .unwrap();
    assert_eq!(decoded.source_text(), Some(SOURCE));
    assert_eq!(decoded.source_text().unwrap().as_ptr(), SOURCE.as_ptr());
    assert_eq!(decoded.encode_trusted(), program.encode_trusted());
    assert!(namespace.decode(Rc::new(external.clone())).is_err());
    assert!(
        namespace
            .decode_with_static_source(Rc::new(external.clone()), None)
            .is_err()
    );
    assert!(
        namespace
            .decode_with_static_source(Rc::new(external), Some(OTHER))
            .is_err()
    );
}

#[test]
fn shared_metadata_preserves_prefix_ids_source_and_deferred_functions() {
    let mut compiler = crate::NativeJsCompiler::new(true);
    let first = compiler
        .compile_script(
            "function earlier() { return globalThis.earlier; }",
            "earlier.js",
            Default::default(),
        )
        .unwrap();
    let later = compiler
        .compile_script("globalThis.later = 42;", "later.js", Default::default())
        .unwrap();
    let entry = compiler.finish(later).unwrap();
    let namespace = NativeProgramNamespace::from_entry(&entry).unwrap();
    let bytes = namespace.encode(&first).unwrap();
    let decoded = namespace.decode(Rc::new(bytes)).unwrap();
    assert_eq!(
        decoded.atoms.iter().collect::<Vec<_>>(),
        first.atoms.iter().collect::<Vec<_>>()
    );
    assert!(decoded.atoms.belongs_to(&namespace.atoms));
    assert_eq!(
        &*decoded.source.as_ref().unwrap().text,
        &*first.source.as_ref().unwrap().text
    );
    assert_eq!(decoded.function_count(), first.function_count());
    assert_eq!(decoded.encode_trusted(), first.encode_trusted());
}

#[test]
fn shared_metadata_rejects_foreign_namespaces_and_corruption() {
    let first = crate::Engine::specialize("globalThis.first = 1;", "first.js").unwrap();
    let other = crate::Engine::specialize("globalThis.other = 1;", "other.js").unwrap();
    let namespace = NativeProgramNamespace::from_entry(&first).unwrap();
    let foreign = NativeProgramNamespace::from_entry(&other).unwrap();
    assert!(namespace.encode(&other).is_err());
    let bytes = namespace.encode(&first).unwrap();
    assert!(foreign.decode(Rc::new(bytes.clone())).is_err());
    let mut damaged = bytes;
    damaged[0] ^= 1;
    assert!(namespace.decode(Rc::new(damaged)).is_err());
    assert!(namespace.decode(Rc::new(Vec::<u8>::new())).is_err());
}
