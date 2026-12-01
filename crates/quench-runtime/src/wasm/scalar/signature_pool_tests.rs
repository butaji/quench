use super::*;

#[test]
fn accepts_uses_pool_identity_only_as_a_sufficient_fast_path() {
    let i32_signature = WasmSignature {
        params: vec![WasmType::I32],
        results: vec![WasmType::I32],
    };
    let i64_signature = WasmSignature {
        params: vec![WasmType::I32],
        results: vec![WasmType::I64],
    };
    let declarations = super::super::WasmTypes::default();
    let same_pool = WasmSignatures::with_imports(
        "signature-identity",
        &[],
        [
            WasmCallableType::Embedded(i32_signature.clone()),
            WasmCallableType::Embedded(i64_signature.clone()),
        ],
        &declarations,
    )
    .unwrap();
    let structurally_equal_other_pool = WasmSignatures::with_imports(
        "signature-identity",
        &[],
        [WasmCallableType::Embedded(i32_signature)],
        &declarations,
    )
    .unwrap();
    let different_other_pool = WasmSignatures::with_imports(
        "signature-identity",
        &[],
        [WasmCallableType::Embedded(i64_signature)],
        &declarations,
    )
    .unwrap();
    assert!(same_pool.accepts(0, &same_pool, 0, true));
    assert!(!same_pool.accepts(0, &same_pool, 1, false));
    assert!(same_pool.accepts(0, &structurally_equal_other_pool, 0, false));
    assert!(!same_pool.accepts(0, &different_other_pool, 0, false));
}

#[test]
fn equal_function_facts_share_one_signature_and_unused_types_do_not_become_functions() {
    equal_function_facts_share_one_signature();
    let (declarations, declared) = reference_declarations_accept_only_their_own_shape();
    projected_imports_share_one_declared_type(&declarations, &declared);
}

/// Equal embedded signatures share one entry, and an unused type adds no function.
fn equal_function_facts_share_one_signature() {
    let signature = WasmSignature {
        params: vec![WasmType::I32],
        results: vec![WasmType::I32],
    };
    let mut pool = WasmSignatures::with_imports(
        "pool-domains",
        &[],
        [
            WasmCallableType::Embedded(signature.clone()),
            WasmCallableType::Embedded(signature.clone()),
        ],
        &super::super::WasmTypes::default(),
    )
    .unwrap();
    assert!(std::ptr::eq(pool.get(0).unwrap(), pool.get(1).unwrap()));
    assert_eq!(
        pool.intern("pool-domains", WasmCallableType::Embedded(signature))
            .unwrap(),
        0
    );
    let unused = pool
        .intern(
            "pool-domains",
            WasmCallableType::Embedded(WasmSignature {
                params: vec![WasmType::F64],
                results: vec![],
            }),
        )
        .unwrap();
    assert!(pool.type_signature(unused).is_some());
    assert_eq!(pool.function_count(), 2);
    assert!(pool.get(2).is_none());
    assert!(pool.type_signature(u32::MAX).is_none());
}

/// A reference-typed declaration matches only the signature it names, and embedded and declared signatures accept each other.
fn reference_declarations_accept_only_their_own_shape() -> (super::super::WasmTypes, WasmSignatures)
{
    let reference_signature = WasmSignature {
        params: vec![WasmType::FUNCREF],
        results: vec![],
    };
    let concrete = wasmparser::RefType::new(
        true,
        wasmparser::HeapType::Concrete(wasmparser::UnpackedIndex::Module(0)),
    )
    .unwrap();
    let declarations = super::super::WasmTypes::from_functions([
        wasmparser::FuncType::new([wasmparser::ValType::Ref(wasmparser::RefType::FUNCREF)], []),
        wasmparser::FuncType::new([wasmparser::ValType::Ref(concrete)], []),
    ]);
    assert!(declarations.matches_implicit_function(0, &reference_signature));
    assert!(!declarations.matches_implicit_function(1, &reference_signature));
    let declared = WasmSignatures::with_imports(
        "pool-domains",
        &[],
        [WasmCallableType::Declared(0)],
        &declarations,
    )
    .unwrap();
    let embedded = WasmSignatures::with_imports(
        "pool-domains",
        &[],
        [WasmCallableType::Embedded(reference_signature)],
        &super::super::WasmTypes::default(),
    )
    .unwrap();
    assert!(declared.accepts(0, &embedded, 0, false));
    assert!(embedded.accepts(0, &declared, 0, false));
    (declarations, declared)
}

/// Projected function imports of one declared type share one type index and reference type.
fn projected_imports_share_one_declared_type(
    declarations: &super::super::WasmTypes,
    declared: &WasmSignatures,
) {
    let imports: Vec<_> = [false, true]
        .into_iter()
        .enumerate()
        .map(|(index, exact)| WasmFunctionImport {
            exact,
            ty: WasmCallableType::Declared(0),
            name: super::super::WasmImportName {
                index: index as u32,
                module: "owner".into(),
                name: "function".into(),
            },
        })
        .collect();
    let projected = WasmSignatures::with_imports(
        "pool-domains",
        &imports,
        [WasmCallableType::Declared(0)],
        &declarations,
    )
    .unwrap();
    assert_eq!(
        projected.function_type_index(0),
        projected.function_type_index(1)
    );
    assert_eq!(
        projected.function_type_index(1),
        projected.function_type_index(2)
    );
    projected_function_references_are_declared(&projected, declared);
}

/// The projected functions of the imports are typed as declared functions, and the embedded declared signature
/// accepts no unrelated signature.
fn projected_function_references_are_declared(
    projected: &WasmSignatures,
    declared: &WasmSignatures,
) {
    for (function, exact) in [false, true, true].into_iter().enumerate() {
        assert_eq!(
            projected.function_reference_type(function),
            Some(WasmType::Reference {
                kind: WasmReferenceKind::DeclaredFunction { index: 0, exact },
                nullable: false,
            })
        );
    }
    assert!(!declared.accepts_embedded(
        0,
        &WasmSignature {
            params: vec![WasmType::FUNC],
            results: vec![],
        }
    ));
}
