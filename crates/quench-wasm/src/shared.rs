//! Decode validated modules for the shared VM. There is no executor here.

use crate::error::UnsupportedReason;
use crate::index::FuncIndex;
use crate::{Module, WasmError};

use quench_runtime::{
    Engine, WasmData, WasmDataMode, WasmFunction, WasmFunctionBody, WasmGlobal,
    WasmGlobalInitializer, WasmI32Function, WasmMemory, WasmModule, WasmType, WasmTypes,
};
use wasmparser::{Encoding, ExternalKind, Parser, Payload, ValType};

/// Defined functions from which the interpreter lowers a module's functions on their first
/// calls; a smaller module lowers at once, as compiled code always does.
const LAZY_LOWERING_FUNCTIONS: usize = 64;

mod scan;
use scan::SharedSections;

mod sections;
use sections::{decode_data_section, decode_elements, decode_import_section, decode_table_section};

impl Module<'_> {
    /// Lower i32 module functions with one selected exported entry into the
    /// JavaScript VM's residual bytecode. Stateful modules and start functions
    /// require instantiation; unsupported operators fail explicitly.
    pub fn lower_shared_i32(&self, export: &str) -> Result<WasmI32Function, WasmError> {
        let function = self.lower_shared(export)?;
        let signature = function.signature();
        if signature
            .params
            .iter()
            .chain(&signature.results)
            .any(|ty| *ty != WasmType::I32)
        {
            return Err(WasmError::Unsupported(UnsupportedReason::TypedBoundary));
        }
        Ok(function)
    }

    /// Lower validated module functions into the single shared VM.
    pub fn lower_shared(&self, export: &str) -> Result<WasmFunction, WasmError> {
        let (module, index) =
            self.lower_shared_definition(Some(export), quench_runtime::ExecutionMode::Interpreted)?;
        index
            .and_then(|index| module.function(index.get()))
            .ok_or_else(|| {
                WasmError::Unsupported(UnsupportedReason::UnknownFunctionExport(export.to_owned()))
            })
    }

    /// Lower module facts without requiring a function or an export.
    pub fn lower_shared_module(&self) -> Result<WasmModule, WasmError> {
        self.lower_shared_module_for(quench_runtime::ExecutionMode::Interpreted)
    }

    /// Lower module facts for the execution mode that will run them.
    pub fn lower_shared_module_for(
        &self,
        mode: quench_runtime::ExecutionMode,
    ) -> Result<WasmModule, WasmError> {
        self.lower_shared_definition(None, mode)
            .map(|(module, _)| module)
    }

    fn lower_shared_definition(
        &self,
        export: Option<&str>,
        mode: quench_runtime::ExecutionMode,
    ) -> Result<(WasmModule, Option<FuncIndex>), WasmError> {
        let sections = SharedSections::scan(self.bytes(), export)?;
        let name = export.unwrap_or("wasm-instance");
        let lowered = lower_functions(self.bytes(), &sections, name, export, mode)?;
        let module = match sections.start {
            Some(index) => lowered.with_start(index.get()),
            None => Ok(lowered),
        }
        .map_err(WasmError::lowering)?;
        let module = module
            .with_exports(sections.exports)
            .with_custom_sections(sections.custom_sections);
        Ok((module, sections.selected))
    }
}

/// Lowers the functions of `sections`. A large module's functions are lowered on their first
/// calls, from one kept copy of its code section: most of a toolchain's output never runs.
fn lower_functions(
    bytes: &[u8],
    sections: &SharedSections<'_>,
    name: &str,
    export: Option<&str>,
    mode: quench_runtime::ExecutionMode,
) -> Result<WasmModule, WasmError> {
    let private_code = || {
        let span = sections.code_section.as_ref()?;
        if span.len() <= 4096
            && sections.functions.len() == sections.bodies.len()
            && sections.memories.len() == 1 && sections.memories[0].import.is_none()
            && !sections.memories[0].ty.shared && !sections.memories[0].ty.memory64
            && sections.globals.is_empty() && sections.data.is_empty() && sections.tags.is_empty()
            && sections.function_imports.is_empty() && sections.start.is_none()
        {
            sections.lazy_code(bytes, span).with_private_calls(
                &sections.tables,
                &sections.elements,
                &sections.exports,
            )
        } else {
            None
        }
    };
    let lowered = if let Some(range) = sections.lazy_range(export, mode) {
        Engine::lower_wasm_module_lazily(
            name,
            sections.lazy_code(bytes, range),
            &sections.types,
            &sections.globals,
            &sections.memories,
            &sections.data,
            &sections.tables,
            &sections.elements,
            &sections.function_imports,
            &sections.tags,
        )
    } else if let Some(code) = private_code() {
        Engine::lower_wasm_with_private_memory(name, code, &sections.types, &sections.memories[0])
    } else {
        Engine::lower_wasm_module_for(
            name,
            sections.function_inputs()?,
            &sections.types,
            &sections.globals,
            &sections.memories,
            &sections.data,
            &sections.tables,
            &sections.elements,
            &sections.function_imports,
            &sections.tags,
        )
    };
    lowered.map_err(WasmError::lowering)
}

/// Decode a global section into `globals` under `types`, checking each initializer.
pub fn decode_globals(
    reader: wasmparser::GlobalSectionReader<'_>,
    globals: &mut Vec<WasmGlobal>,
    types: &WasmTypes,
) -> Result<(), WasmError> {
    for global in reader {
        let global = global.map_err(parse_error)?;
        let ty = types
            .callable_value_type(global.ty.content_type)
            .ok_or(WasmError::Unsupported(UnsupportedReason::GlobalType))?;
        let initial = WasmGlobalInitializer::Expression(
            Engine::lower_wasm_constant_expression(
                "wasm-global-initializer",
                ty,
                globals,
                global.init_expr.get_operators_reader(),
            )
            .map_err(WasmError::lowering)?,
        );
        if global.ty.shared {
            return Err(WasmError::Unsupported(UnsupportedReason::SharedGlobal));
        }
        globals.push(WasmGlobal {
            initial,
            mutable: global.ty.mutable,
        });
    }
    Ok(())
}

fn value_type(ty: ValType) -> Result<WasmType, WasmError> {
    WasmType::from_wasm(ty).ok_or(WasmError::Unsupported(UnsupportedReason::ValueType))
}

fn parse_error(error: wasmparser::BinaryReaderError) -> WasmError {
    WasmError::Parse(error)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod call_tests;
#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod float_tests;
#[cfg(test)]
mod integer_tests;
#[cfg(test)]
mod scalar_tests;
