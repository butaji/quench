//! Walks a shared module's sections once, collecting what lowering needs from each.

use super::*;
use crate::index::{FuncIndex, TypeIndex};

use std::ops::Range;

/// The sections of one shared module, decoded in file order.
#[derive(Default)]
pub(super) struct SharedSections<'a> {
    pub(super) types: WasmTypes,
    pub(super) functions: Vec<TypeIndex>,
    pub(super) function_imports: Vec<quench_runtime::WasmFunctionImport>,
    pub(super) bodies: Vec<wasmparser::FunctionBody<'a>>,
    pub(super) globals: Vec<WasmGlobal>,
    pub(super) memories: Vec<WasmMemory>,
    pub(super) data: Vec<WasmData>,
    pub(super) tables: Vec<quench_runtime::WasmTable>,
    pub(super) elements: Vec<quench_runtime::WasmElement>,
    pub(super) start: Option<FuncIndex>,
    pub(super) tags: Vec<quench_runtime::WasmTag>,
    pub(super) exports: Vec<quench_runtime::WasmExport>,
    pub(super) custom_sections: Vec<quench_runtime::WasmCustomSection>,
    pub(super) code_section: Option<Range<usize>>,
    pub(super) selected: Option<FuncIndex>,
}

impl<'a> SharedSections<'a> {
    /// Decodes every section of `bytes`; `export` selects the function export to lower.
    pub(super) fn scan(bytes: &'a [u8], export: Option<&str>) -> Result<Self, WasmError> {
        let mut sections = Self::default();
        for payload in Parser::new(0).parse_all(bytes) {
            sections.push(payload.map_err(parse_error)?)?;
        }
        sections.selected = export.and_then(|name| {
            sections
                .exports
                .iter()
                .rfind(|item| item.name == name && item.kind == ExternalKind::Func)
                .map(|item| FuncIndex::new(item.index))
        });
        Ok(sections)
    }

    /// The code section's range when the module is lowered lazily, as the interpreter does
    /// for a large module without an export selection.
    pub(super) fn lazy_range(
        &self,
        export: Option<&str>,
        mode: quench_runtime::ExecutionMode,
    ) -> Option<&Range<usize>> {
        self.code_section.as_ref().filter(|_| {
            export.is_none()
                && mode == quench_runtime::ExecutionMode::Interpreted
                && self.bodies.len() >= LAZY_LOWERING_FUNCTIONS
                && self.functions.len() == self.bodies.len()
        })
    }

    /// Residual lazy code over the module's kept code section `bytes[range]`.
    pub(super) fn lazy_code(
        &self,
        bytes: &[u8],
        range: &Range<usize>,
    ) -> quench_runtime::WasmLazyCode {
        quench_runtime::WasmLazyCode::new(
            bytes[range.start..range.end].into(),
            range.start,
            self.functions
                .iter()
                .zip(&self.bodies)
                .map(|(ty, body)| {
                    let span = body.range();
                    quench_runtime::WasmLazyBody {
                        ty: ty.get(),
                        start: span.start as u32,
                        end: span.end as u32,
                    }
                })
                .collect(),
        )
    }

    /// Each defined function's type and decoded locals and operators, in code order.
    pub(super) fn function_inputs(
        &self,
    ) -> Result<Vec<WasmFunctionBody<wasmparser::OperatorsReader<'a>>>, WasmError> {
        self.functions
            .iter()
            .zip(&self.bodies)
            .map(|(type_index, body)| {
                Ok(WasmFunctionBody {
                    ty: quench_runtime::WasmCallableType::Declared(type_index.get()),
                    locals: body_locals(body)?,
                    operators: body.get_operators_reader().map_err(parse_error)?,
                })
            })
            .collect()
    }

    fn push(&mut self, payload: Payload<'a>) -> Result<(), WasmError> {
        match payload {
            Payload::Version {
                encoding: Encoding::Module,
                ..
            }
            | Payload::End(_)
            | Payload::DataCountSection { .. } => Ok(()),
            Payload::CodeSectionStart { range, .. } => {
                self.code_section = Some(range);
                Ok(())
            }
            Payload::CodeSectionEntry(body) => {
                self.bodies.push(body);
                Ok(())
            }
            Payload::CustomSection(reader) => {
                self.custom_sections
                    .push(quench_runtime::WasmCustomSection {
                        name: reader.name().into(),
                        bytes: reader.data().into(),
                    });
                Ok(())
            }
            Payload::StartSection { func, .. } => {
                self.start = Some(FuncIndex::new(func));
                Ok(())
            }
            section => self.push_declarations(section),
        }
    }

    fn push_declarations(&mut self, payload: Payload<'a>) -> Result<(), WasmError> {
        match payload {
            Payload::TypeSection(reader) => self.decode_types(reader),
            Payload::ImportSection(reader) => decode_import_section(
                reader,
                &mut self.function_imports,
                &mut self.tags,
                &mut self.tables,
                &mut self.memories,
                &mut self.globals,
                &self.types,
            ),
            Payload::TagSection(reader) => self.decode_tags(reader),
            Payload::FunctionSection(reader) => self.decode_functions(reader),
            Payload::ExportSection(reader) => self.decode_exports(reader),
            section => self.push_definitions(section),
        }
    }

    fn push_definitions(&mut self, payload: Payload<'a>) -> Result<(), WasmError> {
        match payload {
            Payload::GlobalSection(reader) => {
                decode_globals(reader, &mut self.globals, &self.types)
            }
            Payload::ElementSection(reader) => {
                decode_elements(reader, &self.globals, &self.tables, &self.types)
                    .map(|elements| self.elements = elements)
            }
            Payload::TableSection(reader) => {
                decode_table_section(reader, &mut self.tables, &self.globals, &self.types)
            }
            Payload::MemorySection(reader) => self.decode_memories(reader),
            Payload::DataSection(reader) => {
                decode_data_section(reader, &mut self.data, &self.globals, &self.memories)
            }
            _ => Err(WasmError::Unsupported(UnsupportedReason::StatefulSection)),
        }
    }

    fn decode_types(&mut self, reader: wasmparser::TypeSectionReader<'a>) -> Result<(), WasmError> {
        let groups = reader
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .map_err(parse_error)?;
        self.types = WasmTypes::from_groups(groups);
        Ok(())
    }

    fn decode_tags(&mut self, reader: wasmparser::TagSectionReader<'a>) -> Result<(), WasmError> {
        for tag in reader {
            self.tags.push(quench_runtime::WasmTag {
                ty: tag.map_err(parse_error)?.func_type_idx,
                import: None,
            });
        }
        Ok(())
    }

    fn decode_functions(
        &mut self,
        reader: wasmparser::FunctionSectionReader<'a>,
    ) -> Result<(), WasmError> {
        for ty in reader {
            self.functions
                .push(TypeIndex::new(ty.map_err(parse_error)?));
        }
        Ok(())
    }

    fn decode_exports(
        &mut self,
        reader: wasmparser::ExportSectionReader<'a>,
    ) -> Result<(), WasmError> {
        for item in reader {
            let item = item.map_err(parse_error)?;
            self.exports.push(quench_runtime::WasmExport {
                name: item.name.to_owned(),
                kind: item.kind,
                index: item.index,
            });
        }
        Ok(())
    }

    fn decode_memories(
        &mut self,
        reader: wasmparser::MemorySectionReader<'a>,
    ) -> Result<(), WasmError> {
        for memory in reader {
            self.memories.push(WasmMemory {
                ty: memory.map_err(parse_error)?,
                import: None,
            });
        }
        Ok(())
    }
}

/// Decodes a function body's locals, each declared run expanded to one entry per local.
fn body_locals(body: &wasmparser::FunctionBody<'_>) -> Result<Vec<ValType>, WasmError> {
    let mut locals = Vec::new();
    for local in body.get_locals_reader().map_err(parse_error)? {
        let (count, ty) = local.map_err(parse_error)?;
        let count = usize::try_from(count)
            .map_err(|_| WasmError::Unsupported(UnsupportedReason::TooManyLocals))?;
        let length = locals
            .len()
            .checked_add(count)
            .filter(|length| *length <= usize::from(u16::MAX))
            .ok_or_else(|| WasmError::Unsupported(UnsupportedReason::TooManyLocals))?;
        locals.resize(length, ty);
    }
    Ok(locals)
}
