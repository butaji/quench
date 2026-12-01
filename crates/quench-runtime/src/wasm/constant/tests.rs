use super::*;

#[test]
fn initializer_facts_fold_once_and_unresolved_dependencies_remain_instance_owned() {
    let imported = WasmGlobal {
        mutable: false,
        initial: WasmGlobalInitializer::Import {
            ty: WasmType::I32,
            name: super::super::WasmImportName {
                index: 0,
                module: "owner".into(),
                name: "offset".into(),
            },
        },
    };
    let operators = || {
        [
            Operator::GlobalGet { global_index: 0 },
            Operator::I32Const { value: 3 },
            Operator::I32Mul,
            Operator::End,
        ]
        .into_iter()
        .map(Ok)
    };
    let globals = [imported];
    let function = Engine::lower_wasm_constant_expression(
        "function-facts",
        WasmType::FUNCREF,
        &[],
        [Operator::RefFunc { function_index: 0 }, Operator::End]
            .into_iter()
            .map(Ok),
    )
    .unwrap();
    assert!(matches!(
        &function.representation,
        ConstantExpression::Dependent { operators, .. }
            if matches!(operators.as_ref(), [ConstantOperator::Function(_)])
    ));

    let allocated = Engine::lower_wasm_constant_expression(
        "instance-owned-struct",
        WasmType::Reference {
            kind: super::super::WasmReferenceKind::Internal(wasmparser::AbstractHeapType::Any),
            nullable: true,
        },
        &[],
        [
            Operator::StructNewDefault {
                struct_type_index: 0,
            },
            Operator::End,
        ]
        .into_iter()
        .map(Ok),
    )
    .unwrap();
    assert!(matches!(
        allocated.representation,
        ConstantExpression::Dependent { .. }
    ));
    assert!(
        allocated
            .evaluate("ownerless-struct", None, |_| panic!(
                "ownerless allocation must reject before effects"
            ))
            .is_err()
    );

    for constructor in [
        Operator::ArrayNewDefault {
            array_type_index: 0,
        },
        Operator::ArrayNewFixed {
            array_type_index: 0,
            array_size: 1,
        },
    ] {
        let array = Engine::lower_wasm_constant_expression(
            "array-facts",
            WasmType::Reference {
                kind: super::super::WasmReferenceKind::Internal(wasmparser::AbstractHeapType::Any),
                nullable: true,
            },
            &[],
            [Operator::I32Const { value: 1 }, constructor, Operator::End]
                .into_iter()
                .map(Ok),
        )
        .unwrap();
        assert!(matches!(
            array.representation,
            ConstantExpression::Dependent { .. }
        ));
        assert!(
            array
                .evaluate("ownerless-array", None, |_| panic!(
                    "ownerless allocation must reject before effects"
                ))
                .is_err()
        );
    }
    // A function reference is an instance's fact: with no owner its dependency stays unresolved.
    assert!(
        function
            .evaluate("function-facts", None, |_| Err(Diagnostic::unsupported(
                "function-facts",
                "no owner"
            )))
            .is_err()
    );
    let expression = Engine::lower_wasm_constant_expression(
        "initializer-facts",
        WasmType::I32,
        &globals,
        operators(),
    )
    .unwrap();
    assert!(matches!(
        expression.representation,
        ConstantExpression::Dependent { .. }
    ));
    assert!(
        expression
            .evaluate("initializer-facts", None, |_| Err(Diagnostic::unsupported(
                "initializer-facts",
                "unresolved import"
            )))
            .is_err()
    );
    for value in [7, 11] {
        assert_eq!(
            expression
                .evaluate("instance", None, |dependency| {
                    assert!(matches!(dependency, WasmInitializerEffect::Global(0)));
                    Ok(WasmValue::I32(value))
                })
                .unwrap(),
            WasmValue::I32(value * 3)
        );
    }
    let globals = [WasmGlobal {
        initial: WasmValue::I32(7).into(),
        mutable: false,
    }];
    let folded = Engine::lower_wasm_constant_expression(
        "initializer-facts",
        WasmType::I32,
        &globals,
        operators(),
    )
    .unwrap();
    assert_eq!(
        folded.representation,
        ConstantExpression::Known(WasmValue::I32(21))
    );
    assert_eq!(
        folded
            .evaluate("instance", None, |_| panic!(
                "known fact needs no environment"
            ))
            .unwrap(),
        WasmValue::I32(21)
    );
    let invalid_globals = [WasmGlobal {
        mutable: true,
        ..globals[0].clone()
    }];
    assert!(
        Engine::lower_wasm_constant_expression(
            "initializer-facts",
            WasmType::I32,
            &invalid_globals,
            operators()
        )
        .is_err()
    );
    assert!(
        Engine::lower_wasm_constant_expression(
            "initializer-facts",
            WasmType::I32,
            &[],
            operators()
        )
        .is_err()
    );
    assert!(
        Engine::lower_wasm_constant_expression(
            "initializer-facts",
            WasmType::I64,
            &globals,
            operators()
        )
        .is_err()
    );
    assert!(
        Engine::lower_wasm_constant_expression(
            "initializer-facts",
            WasmType::I32,
            &globals,
            [
                Operator::I32Const { value: 1 },
                Operator::End,
                Operator::End
            ]
            .into_iter()
            .map(Ok)
        )
        .is_err()
    );
}
