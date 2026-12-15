use crate::wasm::unsupported::WasmUnsupported;
use super::*;

/// The table, memory and instance-binding limits, which are checked before any function
/// lowers.
pub(super) fn check_instance_declarations(
    name: &str,
    types: &WasmTypes,
    globals: &[WasmGlobal],
    memories: &[WasmMemory],
    data: &[WasmData],
    tables: &[WasmTable],
    elements: &[WasmElement],
    imports: &[WasmFunctionImport],
    tags: &[WasmTag],
) -> Result<(), Diagnostic> {
    check_table_and_memory_declarations(name, types, memories, tables)?;
    check_tag_types(name, types, tags)?;
    if globals
        .len()
        .checked_add(memories.len())
        .and_then(|len| len.checked_add(data.len()))
        .and_then(|len| len.checked_add(tables.len()))
        .and_then(|len| len.checked_add(elements.len()))
        .and_then(|len| len.checked_add(imports.len()))
        .and_then(|len| len.checked_add(tags.len()))
        .is_none_or(|len| len > usize::from(u16::MAX) + 1)
    {
        return Err(Diagnostic::unsupported(
            name,
            WasmUnsupported::TooManyInstanceBindings,
        ));
    }
    Ok(())
}

/// Each tag's type: a function type of the module that returns nothing (exception handling's
/// tag types), checked here for a module given as declarations rather than decoded.
fn check_tag_types(name: &str, types: &WasmTypes, tags: &[WasmTag]) -> Result<(), Diagnostic> {
    for tag in tags {
        let index = usize::try_from(tag.ty)
            .map_err(|_| Diagnostic::unsupported(name, WasmUnsupported::UnknownTagType))?;
        if !types.function(name, index)?.results().is_empty() {
            return Err(Diagnostic::unsupported(name, WasmUnsupported::TagTypeHasResults));
        }
    }
    Ok(())
}

/// The table and memory declarations an instance supports.
fn check_table_and_memory_declarations(
    name: &str,
    types: &WasmTypes,
    memories: &[WasmMemory],
    tables: &[WasmTable],
) -> Result<(), Diagnostic> {
    if tables
        .iter()
        .any(|table| !table::supported_table(&table.ty, types))
    {
        return Err(Diagnostic::unsupported(
            name,
            WasmUnsupported::UnsupportedTableDeclaration,
        ));
    }
    if memories
        .iter()
        .any(|memory| !memory::supported_memory(&memory.ty))
    {
        return Err(Diagnostic::unsupported(name, WasmUnsupported::InvalidMemoryLimits));
    }
    Ok(())
}

/// The element segments: their sizes, reference types and table targets.
pub(super) fn check_element_segments(
    name: &str,
    types: &WasmTypes,
    tables: &[WasmTable],
    elements: &[WasmElement],
) -> Result<(), Diagnostic> {
    for element in elements {
        if u32::try_from(element.items.len()).is_err() {
            return Err(Diagnostic::unsupported(name, WasmUnsupported::TooManyElementItems));
        }
        if types
            .callable_value_type(wasmparser::ValType::Ref(element.element_type))
            .is_none()
        {
            return Err(Diagnostic::unsupported(
                name,
                WasmUnsupported::UnsupportedElementReferenceType,
            ));
        }
        if let WasmElementMode::Active { table, .. } = &element.mode {
            tables
                .get(*table as usize)
                .ok_or_else(|| Diagnostic::unsupported(name, WasmUnsupported::ElementTableOutOfBounds))?;
        }
    }
    Ok(())
}
/// The data segments: their sizes and memory targets.
pub(super) fn check_data_segments(
    name: &str,
    memories: &[WasmMemory],
    data: &[WasmData],
) -> Result<(), Diagnostic> {
    for segment in data {
        if u32::try_from(segment.bytes.len()).is_err() {
            return Err(Diagnostic::unsupported(
                name,
                WasmUnsupported::DataSegmentIndexOverflow,
            ));
        }
        if let WasmDataMode::Active { memory, .. } = &segment.mode {
            memories.get(*memory as usize).ok_or_else(|| {
                Diagnostic::unsupported(name, WasmUnsupported::DataMemoryOutOfBounds)
            })?;
        }
    }
    Ok(())
}
/// The import indices must cover `0..n` in order.
pub(super) fn check_import_indices(
    name: &str,
    imports: &[scalar::CallableImport],
    globals: &[WasmGlobal],
    memories: &[WasmMemory],
    tables: &[WasmTable],
    tags: &[WasmTag],
) -> Result<(), Diagnostic> {
    let mut import_indices: Vec<_> = import_names(imports, globals, memories, tables, tags)
        .map(|(name, _)| name.index)
        .collect();
    import_indices.sort_unstable();
    if import_indices
        .iter()
        .enumerate()
        .any(|(index, stored)| index as u64 != u64::from(*stored))
    {
        return Err(Diagnostic::unsupported(
            name,
            WasmUnsupported::InvalidImportIndexDomain,
        ));
    }
    Ok(())
}
