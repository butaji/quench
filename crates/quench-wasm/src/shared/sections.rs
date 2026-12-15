use super::*;
use crate::index::{MemoryIndex, TableIndex};

/// Pushes one import of the given kind, each into the list its kind fills.
/// Pushes a function import, exact or not, of the declared type `index`.
fn push_function_import(
    ty: wasmparser::TypeRef,
    index: u32,
    name: quench_runtime::WasmImportName,
    function_imports: &mut Vec<quench_runtime::WasmFunctionImport>,
) {
    function_imports.push(quench_runtime::WasmFunctionImport {
        exact: matches!(ty, wasmparser::TypeRef::FuncExact(_)),
        ty: quench_runtime::WasmCallableType::Declared(index),
        name,
    })
}

/// Pushes a mutable or immutable global import whose type is a supported value type.
fn push_global_import(
    ty: wasmparser::GlobalType,
    name: quench_runtime::WasmImportName,
    globals: &mut Vec<WasmGlobal>,
    types: &WasmTypes,
) -> Result<(), WasmError> {
    globals.push(WasmGlobal {
        initial: WasmGlobalInitializer::Import {
            ty: types
                .callable_value_type(ty.content_type)
                .ok_or_else(|| WasmError::Unsupported(UnsupportedReason::GlobalType))?,
            name,
        },
        mutable: ty.mutable,
    });
    Ok(())
}

fn push_import(
    ty: wasmparser::TypeRef,
    name: quench_runtime::WasmImportName,
    function_imports: &mut Vec<quench_runtime::WasmFunctionImport>,
    tags: &mut Vec<quench_runtime::WasmTag>,
    tables: &mut Vec<quench_runtime::WasmTable>,
    memories: &mut Vec<WasmMemory>,
    globals: &mut Vec<WasmGlobal>,
    types: &WasmTypes,
) -> Result<(), WasmError> {
    match ty {
        wasmparser::TypeRef::Func(index) | wasmparser::TypeRef::FuncExact(index) => {
            push_function_import(ty, index, name, function_imports)
        }
        wasmparser::TypeRef::Tag(ty) => tags.push(quench_runtime::WasmTag {
            ty: ty.func_type_idx,
            import: Some(name),
        }),
        wasmparser::TypeRef::Table(ty) => tables.push(quench_runtime::WasmTable {
            ty,
            initializer: quench_runtime::WasmTableInitializer::Import(name),
        }),
        wasmparser::TypeRef::Memory(ty) => memories.push(WasmMemory {
            ty,
            import: Some(name),
        }),
        wasmparser::TypeRef::Global(ty) if !ty.shared => {
            push_global_import(ty, name, globals, types)?
        }
        _ => {
            return Err(WasmError::Unsupported(UnsupportedReason::ImportKind));
        }
    }
    Ok(())
}

pub(super) fn decode_import_section(
    reader: wasmparser::ImportSectionReader<'_>,
    function_imports: &mut Vec<quench_runtime::WasmFunctionImport>,
    tags: &mut Vec<quench_runtime::WasmTag>,
    tables: &mut Vec<quench_runtime::WasmTable>,
    memories: &mut Vec<WasmMemory>,
    globals: &mut Vec<WasmGlobal>,
    types: &WasmTypes,
) -> Result<(), WasmError> {
    for (index, import) in reader.into_imports().enumerate() {
        let import = import.map_err(parse_error)?;
        let name = quench_runtime::WasmImportName {
            index: u32::try_from(index)
                .map_err(|_| WasmError::Unsupported(UnsupportedReason::TooManyImports))?,
            module: import.module.to_owned(),
            name: import.name.to_owned(),
        };
        push_import(
            import.ty,
            name,
            function_imports,
            tags,
            tables,
            memories,
            globals,
            types,
        )?;
    }
    Ok(())
}

/// Decodes the data segments, whose active offsets are constant expressions over the globals.
/// The mode of a data segment: passive, or active in a memory at a constant offset.
fn data_mode(
    kind: wasmparser::DataKind<'_>,
    memories: &[WasmMemory],
    globals: &[WasmGlobal],
) -> Result<WasmDataMode, WasmError> {
    let mode = match kind {
        wasmparser::DataKind::Passive => WasmDataMode::Passive,
        wasmparser::DataKind::Active {
            memory_index,
            offset_expr,
        } => {
            let memory = MemoryIndex::new(memory_index);
            let offset = Engine::lower_wasm_constant_expression(
                "wasm-data-offset",
                value_type(
                    memories
                        .get(memory.get() as usize)
                        .ok_or_else(|| {
                            WasmError::Unsupported(UnsupportedReason::UnknownDataMemory)
                        })?
                        .ty
                        .index_type(),
                )?,
                globals,
                offset_expr.get_operators_reader(),
            )
            .map_err(WasmError::lowering)?;
            WasmDataMode::Active {
                memory: memory.get(),
                offset,
            }
        }
    };
    Ok(mode)
}

pub(super) fn decode_data_section(
    reader: wasmparser::DataSectionReader<'_>,
    data: &mut Vec<WasmData>,
    globals: &[WasmGlobal],
    memories: &[WasmMemory],
) -> Result<(), WasmError> {
    for segment in reader {
        let segment = segment.map_err(parse_error)?;
        let mode = data_mode(segment.kind, memories, globals)?;
        data.push(WasmData {
            mode,
            bytes: std::rc::Rc::new(segment.data.to_vec()),
        });
    }
    Ok(())
}

/// Decodes the table section, whose initializers are constant expressions.
pub(super) fn decode_table_section(
    reader: wasmparser::TableSectionReader<'_>,
    tables: &mut Vec<quench_runtime::WasmTable>,
    globals: &[WasmGlobal],
    types: &WasmTypes,
) -> Result<(), WasmError> {
    for table in reader {
        let table = table.map_err(parse_error)?;
        let initializer = match table.init {
            wasmparser::TableInit::RefNull => quench_runtime::WasmReferenceInitializer::Null,
            wasmparser::TableInit::Expr(expression) => {
                reference_initializer(table.ty.element_type, expression, globals, types)?
            }
        };
        tables.push(quench_runtime::WasmTable {
            ty: table.ty,
            initializer: initializer.into(),
        });
    }
    Ok(())
}

pub(super) fn reference_initializer(
    ty: wasmparser::RefType,
    expression: wasmparser::ConstExpr<'_>,
    globals: &[WasmGlobal],
    types: &WasmTypes,
) -> Result<quench_runtime::WasmReferenceInitializer, WasmError> {
    let operators = expression
        .get_operators_reader()
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map_err(parse_error)?;
    match operators.as_slice() {
        [wasmparser::Operator::RefNull { .. }, wasmparser::Operator::End] => {
            return Ok(quench_runtime::WasmReferenceInitializer::Null)
        }
        [wasmparser::Operator::RefFunc { function_index }, wasmparser::Operator::End] => {
            return Ok(quench_runtime::WasmReferenceInitializer::Function(
                *function_index,
            ));
        }
        _ => {}
    }
    let expected = types
        .callable_value_type(ValType::Ref(ty))
        .ok_or_else(|| WasmError::Unsupported(UnsupportedReason::ReferenceInitializerType))?;
    Engine::lower_wasm_constant_expression(
        "wasm-reference-initializer",
        expected,
        globals,
        operators.into_iter().map(Ok),
    )
    .map(quench_runtime::WasmReferenceInitializer::Expression)
    .map_err(WasmError::lowering)
}

/// The mode of an element segment: declared, passive, or active in a table at a constant offset.
/// The reference type and the initializers of an element segment's items.
fn element_items(
    items: wasmparser::ElementItems<'_>,
    globals: &[WasmGlobal],
    types: &WasmTypes,
) -> Result<
    (
        wasmparser::RefType,
        Vec<quench_runtime::WasmReferenceInitializer>,
    ),
    WasmError,
> {
    use quench_runtime::WasmReferenceInitializer;
    let (element_type, items) = match items {
        wasmparser::ElementItems::Functions(functions) => (
            wasmparser::RefType::FUNC,
            functions
                .into_iter()
                .map(|index| {
                    index
                        .map(WasmReferenceInitializer::Function)
                        .map_err(parse_error)
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        wasmparser::ElementItems::Expressions(ty, expressions) => {
            let items = expressions
                .into_iter()
                .map(|expression| {
                    reference_initializer(ty, expression.map_err(parse_error)?, globals, types)
                })
                .collect::<Result<Vec<_>, _>>()?;
            (ty, items)
        }
    };
    Ok((element_type, items))
}

fn element_mode(
    kind: wasmparser::ElementKind<'_>,
    globals: &[WasmGlobal],
    tables: &[quench_runtime::WasmTable],
) -> Result<quench_runtime::WasmElementMode, WasmError> {
    use quench_runtime::WasmElementMode;
    let mode = match kind {
        wasmparser::ElementKind::Declared => WasmElementMode::Declared,
        wasmparser::ElementKind::Passive => WasmElementMode::Passive,
        wasmparser::ElementKind::Active {
            table_index,
            offset_expr,
        } => {
            let table = TableIndex::new(table_index.unwrap_or(0));
            let offset = Engine::lower_wasm_constant_expression(
                "wasm-element-offset",
                value_type(
                    tables
                        .get(table.get() as usize)
                        .ok_or_else(|| {
                            WasmError::Unsupported(UnsupportedReason::UnknownElementTable)
                        })?
                        .ty
                        .index_type(),
                )?,
                globals,
                offset_expr.get_operators_reader(),
            )
            .map_err(WasmError::lowering)?;
            WasmElementMode::Active {
                table: table.get(),
                offset,
            }
        }
    };
    Ok(mode)
}

pub(super) fn decode_elements(
    reader: wasmparser::ElementSectionReader<'_>,
    globals: &[WasmGlobal],
    tables: &[quench_runtime::WasmTable],
    types: &WasmTypes,
) -> Result<Vec<quench_runtime::WasmElement>, WasmError> {
    use quench_runtime::WasmElement;
    let mut elements = Vec::new();
    for element in reader {
        let element = element.map_err(parse_error)?;
        let mode = element_mode(element.kind, globals, tables)?;
        let (element_type, items) = element_items(element.items, globals, types)?;
        elements.push(WasmElement {
            mode,
            element_type,
            items: items.into(),
        });
    }
    Ok(elements)
}
