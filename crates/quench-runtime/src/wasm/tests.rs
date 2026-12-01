use super::*;

#[test]
/// Bodies whose control structure or stack shape is invalid: each must fail to lower.
fn invalid_control_bodies() -> [Vec<Operator<'static>>; 5] {
    [
        vec![Operator::Else, Operator::End],
        vec![
            Operator::Br {
                relative_depth: u32::MAX,
            },
            Operator::End,
        ],
        vec![
            Operator::Block {
                blockty: wasmparser::BlockType::Empty,
            },
            Operator::End,
        ],
        vec![
            Operator::I32Const { value: 1 },
            Operator::Block {
                blockty: wasmparser::BlockType::Empty,
            },
            Operator::Drop,
            Operator::End,
            Operator::End,
        ],
        vec![
            Operator::I32Const { value: 1 },
            Operator::If {
                blockty: wasmparser::BlockType::Type(wasmparser::ValType::I32),
            },
            Operator::I32Const { value: 2 },
            Operator::End,
            Operator::End,
        ],
    ]
}

fn lowering_rejects_invalid_control_structure_and_stack_domains() {
    for operators in invalid_control_bodies() {
        assert!(
            Engine::lower_wasm_i32_function(
                "invalid control",
                0,
                0,
                false,
                operators.into_iter().map(Ok)
            )
            .is_err()
        );
    }
}

#[test]
fn hidden_if_inputs_do_not_expand_the_guest_local_index_domain() {
    let types = WasmTypes::from_functions([wasmparser::FuncType::new(
        [wasmparser::ValType::I32],
        [wasmparser::ValType::I32],
    )]);
    let result = Engine::lower_wasm_module_with_types(
        "hidden input local",
        0,
        [WasmFunctionBody {
            ty: crate::WasmCallableType::Embedded(WasmSignature {
                params: vec![],
                results: vec![WasmType::I32],
            }),
            locals: vec![],
            operators: [
                Operator::I32Const { value: 3 },
                Operator::I32Const { value: 0 },
                Operator::If {
                    blockty: wasmparser::BlockType::FuncType(0),
                },
                Operator::I32Const { value: 4 },
                Operator::I32Add,
                Operator::Else,
                Operator::LocalGet { local_index: 0 },
                Operator::I32Add,
                Operator::End,
                Operator::End,
            ]
            .into_iter()
            .map(Ok),
        }],
        &types,
    );
    assert!(
        result.is_err(),
        "compiler scratch locals are not guest declarations"
    );
}

#[test]
fn lowering_boundary_rejects_invalid_operand_and_local_domains() {
    for operators in [
        vec![Operator::I32Add, Operator::End],
        vec![Operator::Call { function_index: 1 }, Operator::End],
        vec![Operator::Call { function_index: 0 }, Operator::End],
        vec![Operator::LocalGet { local_index: 1 }, Operator::End],
        vec![Operator::LocalSet { local_index: 0 }, Operator::End],
        vec![Operator::I32Const { value: 1 }],
        vec![Operator::End],
        vec![
            Operator::I32Const { value: 1 },
            Operator::End,
            Operator::Nop,
        ],
    ] {
        assert!(
            Engine::lower_wasm_i32_function(
                "invalid",
                1,
                0,
                true,
                operators.into_iter().map(Ok)
            )
            .is_err()
        );
    }
    assert!(
        Engine::lower_wasm_i32_function("locals", u16::MAX, 1, false, [Ok(Operator::End)])
            .is_err()
    );
}

#[test]
fn lowering_rejects_stack_depth_outside_result_register_layout() {
    let operators = std::iter::repeat_with(|| Ok(Operator::I32Const { value: 1 }))
        .take(usize::from(crate::bytecode::REGISTER_MASK) + 2);
    assert!(Engine::lower_wasm_i32_function("stack", 0, 0, true, operators).is_err());
}

#[test]
fn residual_validation_rejects_unknown_wasm_numeric_selectors() {
    for (operator, opcode, ty, result_type) in integer_selector_cases()
        .into_iter()
        .chain(float_selector_cases())
    {
        residual_selector_is_rejected(operator, opcode, ty, result_type);
    }
}

/// The integer selectors whose residual rows must be rejected when they name no known selector.
fn integer_selector_cases() -> [(Operator<'static>, Op, WasmType, WasmType); 4] {
    [
        (
            Operator::I32Eqz,
            Op::WasmI32Unary,
            WasmType::I32,
            WasmType::I32,
        ),
        (
            Operator::I64Add,
            Op::WasmI64Binary,
            WasmType::I64,
            WasmType::I64,
        ),
        (
            Operator::I64Clz,
            Op::WasmI64Unary,
            WasmType::I64,
            WasmType::I64,
        ),
        (
            Operator::I32WrapI64,
            Op::WasmScalarConvert,
            WasmType::I64,
            WasmType::I32,
        ),
    ]
}

/// The float selectors, the counterpart of `integer_selector_cases`.
fn float_selector_cases() -> [(Operator<'static>, Op, WasmType, WasmType); 4] {
    [
        (
            Operator::F32Add,
            Op::WasmF32Binary,
            WasmType::F32,
            WasmType::F32,
        ),
        (
            Operator::F32Neg,
            Op::WasmF32Unary,
            WasmType::F32,
            WasmType::F32,
        ),
        (
            Operator::F64Add,
            Op::WasmF64Binary,
            WasmType::F64,
            WasmType::F64,
        ),
        (
            Operator::F64Neg,
            Op::WasmF64Unary,
            WasmType::F64,
            WasmType::F64,
        ),
    ]
}

/// The body of a one-operator function: the operand reads its row needs, then `operator` and the end.
fn selector_operators(opcode: Op, operator: Operator<'static>) -> Vec<Operator<'static>> {
    let mut operators = vec![Operator::LocalGet { local_index: 0 }];
    if opcode
        .field_layout(crate::bytecode::InstructionField::C)
        .is_register_field()
    {
        operators.push(Operator::LocalGet { local_index: 0 });
    }
    operators.extend([operator, Operator::End]);
    operators
}

/// Rewrites the first `opcode` row of the function's residual program into a wide row whose
/// selector is outside the opcode's domain.
fn plant_unknown_wide_selector(function: &mut WasmFunction, opcode: Op) {
    let residual = &mut Rc::make_mut(&mut function.module.program).functions[0];
    let pc = residual.code.iter().position(|i| i.op() == opcode).unwrap();
    let index = residual.wide.len();
    let instruction = residual.code[pc];
    residual.wide.push(WideInstruction::new(
        opcode,
        instruction.a(),
        instruction.b(),
        instruction.c(),
        u32::MAX,
    ));
    residual.code[pc] = Instr::wide(index).unwrap();
}

/// Replaces one numeric row of a lowered function with a wide row whose selector is unknown: the
/// program must fail validation and the runtime must reject it, not trap.
fn residual_selector_is_rejected(
    operator: Operator<'static>,
    opcode: Op,
    ty: WasmType,
    result_type: WasmType,
) {
    let operators = selector_operators(opcode, operator);
    let mut function = Engine::lower_wasm_module(
        "selector",
        0,
        [WasmFunctionBody {
            ty: crate::WasmCallableType::Embedded(WasmSignature {
                params: vec![ty],
                results: vec![result_type],
            }),
            locals: vec![],
            operators: operators.into_iter().map(Ok),
        }],
    )
    .unwrap();
    // The mutated program is a clone, which starts unproven (`ValidationProof`).
    let held = Rc::clone(&function.module.program);
    plant_unknown_wide_selector(&mut function, opcode);
    assert!(
        function.module.program.validate().is_err() && !Rc::ptr_eq(&held, &function.module.program)
    );
    let error = crate::Runtime::new(crate::SystemHost)
        .execute_wasm(&function, &[ty.default_value().unwrap()])
        .unwrap_err();
    assert_eq!(error.wasm_trap(), None);
}

#[test]
fn scalar_conversion_rows_own_input_output_types_and_selector_domain() {
    assert_eq!(ScalarConversionOperator::from_tag(u32::MAX), None);
    for operator in ScalarConversionOperator::ALL {
        let input = operator.source_type().default_value().unwrap();
        let output = operator.apply(input).unwrap();
        assert_eq!(input.ty(), operator.source_type());
        assert_eq!(output.ty(), operator.result_type());
    }
}

#[test]
/// The float row `max` then `nearest` of two binary64 operands, lowered and then serialized and decoded
/// again, so the rows run from the decoded program.
fn serialized_float_function() -> WasmFunction {
    let mut function = Engine::lower_wasm_module(
        "float round trip",
        0,
        [WasmFunctionBody {
            ty: crate::WasmCallableType::Embedded(WasmSignature {
                params: vec![WasmType::F64; 2],
                results: vec![WasmType::F64],
            }),
            locals: vec![],
            operators: [
                Operator::LocalGet { local_index: 0 },
                Operator::LocalGet { local_index: 1 },
                Operator::F64Max,
                Operator::F64Nearest,
                Operator::End,
            ]
            .into_iter()
            .map(Ok),
        }],
    )
    .unwrap();
    let path =
        std::env::temp_dir().join(format!("quench-shared-float-{}.qbc", std::process::id()));
    function.module.program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path);
    std::fs::remove_file(path).unwrap();
    function.module.program = Rc::new(decoded.unwrap());
    function
}

fn serialized_float_rows_preserve_rounding_and_nan_classes() {
    let function = serialized_float_function();
    let mut runtime = crate::Runtime::new(crate::SystemHost);
    assert_eq!(
        runtime
            .execute_wasm(
                &function,
                &[
                    WasmValue::F64(1.0f64.to_bits()),
                    WasmValue::F64(2.5f64.to_bits())
                ]
            )
            .unwrap(),
        Some(WasmValue::F64(2.0f64.to_bits()))
    );
    assert!(
        runtime
            .execute_wasm(
                &function,
                &[
                    WasmValue::F64(0x7ff0_0000_0000_0001),
                    WasmValue::F64(1.0f64.to_bits())
                ]
            )
            .unwrap()
            .unwrap()
            .is_canonical_nan()
    );
}

#[test]
/// The i64 row `div_u` then `clz` of two operands, lowered and then serialized and decoded again, so
/// the rows run from the decoded program.
fn serialized_i64_function() -> WasmFunction {
    let mut function = Engine::lower_wasm_module(
        "i64 round trip",
        0,
        [WasmFunctionBody {
            ty: crate::WasmCallableType::Embedded(WasmSignature {
                params: vec![WasmType::I64; 2],
                results: vec![WasmType::I64],
            }),
            locals: vec![],
            operators: [
                Operator::LocalGet { local_index: 0 },
                Operator::LocalGet { local_index: 1 },
                Operator::I64DivU,
                Operator::I64Clz,
                Operator::End,
            ]
            .into_iter()
            .map(Ok),
        }],
    )
    .unwrap();
    let path =
        std::env::temp_dir().join(format!("quench-shared-i64-{}.qbc", std::process::id()));
    function.module.program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path);
    std::fs::remove_file(path).unwrap();
    function.module.program = Rc::new(decoded.unwrap());
    function
}

fn serialized_i64_numeric_rows_execute_after_decoding() {
    let function = serialized_i64_function();
    let mut runtime = crate::Runtime::new(crate::SystemHost);
    assert_eq!(
        runtime
            .execute_wasm(&function, &[WasmValue::I64(-1), WasmValue::I64(2)])
            .unwrap(),
        Some(WasmValue::I64(1))
    );
    assert_eq!(
        runtime
            .execute_wasm(&function, &[WasmValue::I64(1), WasmValue::I64(0)])
            .unwrap_err()
            .wasm_trap(),
        Some(WasmTrap::IntegerDivideByZero)
    );
}

#[test]
fn serialized_wasm_bits64_preserve_tag_collision_payloads() {
    let bits = 0x7ffc_1234_5678_9abc_u64;
    let mut function = Engine::lower_wasm_module(
        "scalar round trip",
        0,
        [WasmFunctionBody {
            ty: crate::WasmCallableType::Embedded(WasmSignature {
                params: vec![],
                results: vec![WasmType::I64],
            }),
            locals: vec![],
            operators: [Operator::I64Const { value: bits as i64 }, Operator::End]
                .into_iter()
                .map(Ok),
        }],
    )
    .unwrap();
    let path =
        std::env::temp_dir().join(format!("quench-shared-scalars-{}.qbc", std::process::id()));
    function.module.program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path);
    std::fs::remove_file(path).unwrap();
    function.module.program = Rc::new(decoded.unwrap());
    assert_eq!(
        crate::Runtime::new(crate::SystemHost)
            .execute_wasm(&function, &[])
            .unwrap(),
        Some(WasmValue::I64(bits as i64))
    );
}

#[test]
fn serialized_wasm_numeric_rows_execute_after_decoding() {
    let operators = [
        Operator::LocalGet { local_index: 0 },
        Operator::LocalGet { local_index: 1 },
        Operator::I32DivU,
        Operator::I32Clz,
        Operator::End,
    ];
    let mut function = Engine::lower_wasm_i32_function(
        "round-trip",
        2,
        0,
        true,
        operators.into_iter().map(Ok),
    )
    .unwrap();
    let path =
        std::env::temp_dir().join(format!("quench-shared-i32-{}.qbc", std::process::id()));
    function.module.program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path);
    std::fs::remove_file(path).unwrap();
    function.module.program = Rc::new(decoded.unwrap());
    let mut runtime = crate::Runtime::new(crate::SystemHost);
    assert_eq!(
        runtime.execute_wasm_i32(&function, &[-1, 2]).unwrap(),
        Some(1)
    );
    assert_eq!(
        runtime
            .execute_wasm_i32(&function, &[1, 0])
            .unwrap_err()
            .wasm_trap(),
        Some(WasmTrap::IntegerDivideByZero)
    );
}
