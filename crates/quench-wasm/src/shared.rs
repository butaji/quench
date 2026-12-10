//! Decode validated modules for the shared VM. There is no executor here.

use crate::{Error, Module};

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
    pub fn lower_shared_i32(&self, export: &str) -> Result<WasmI32Function, Error> {
        let function = self.lower_shared(export)?;
        if function
            .signature()
            .params
            .iter()
            .any(|ty| *ty != WasmType::I32)
            || function
                .signature()
                .results
                .iter()
                .any(|ty| *ty != WasmType::I32)
        {
            return Err(Error::Unsupported(
                "function requires the typed Wasm boundary".into(),
            ));
        }
        Ok(function)
    }

    /// Lower validated module functions into the single shared VM.
    pub fn lower_shared(&self, export: &str) -> Result<WasmFunction, Error> {
        let (module, index) =
            self.lower_shared_definition(Some(export), quench_runtime::ExecutionMode::Interpreted)?;
        index
            .and_then(|index| module.function(index))
            .ok_or_else(|| Error::Unsupported(format!("unknown function export: {export}")))
    }

    /// Lower module facts without requiring a function or an export.
    pub fn lower_shared_module(&self) -> Result<WasmModule, Error> {
        self.lower_shared_module_for(quench_runtime::ExecutionMode::Interpreted)
    }

    /// Lower module facts for the execution mode that will run them.
    pub fn lower_shared_module_for(
        &self,
        mode: quench_runtime::ExecutionMode,
    ) -> Result<WasmModule, Error> {
        self.lower_shared_definition(None, mode)
            .map(|(module, _)| module)
    }

    fn lower_shared_definition(
        &self,
        export: Option<&str>,
        mode: quench_runtime::ExecutionMode,
    ) -> Result<(WasmModule, Option<u32>), Error> {
        let sections = SharedSections::scan(self.bytes(), export)?;
        let name = export.unwrap_or("wasm-instance");
        let lowered = lower_functions(self.bytes(), &sections, name, export, mode)?;
        let module = match sections.start {
            Some(index) => lowered.with_start(index),
            None => Ok(lowered),
        }
        .map_err(|error| Error::Unsupported(error.to_string()))?;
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
) -> Result<WasmModule, Error> {
    let lowered = match sections.lazy_range(export, mode) {
        Some(range) => Engine::lower_wasm_module_lazily(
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
        ),
        None => Engine::lower_wasm_module_for(
            mode,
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
        ),
    };
    lowered.map_err(|error| Error::Unsupported(error.to_string()))
}

/// Decodes the import section: the function, tag, table, memory and global imports.

/// Decode a global section into `globals` under `types`, checking each initializer.
pub fn decode_globals(
    reader: wasmparser::GlobalSectionReader<'_>,
    globals: &mut Vec<WasmGlobal>,
    types: &WasmTypes,
) -> Result<(), Error> {
    for global in reader {
        let global = global.map_err(parse_error)?;
        let ty = types
            .callable_value_type(global.ty.content_type)
            .ok_or_else(|| Error::Unsupported("unsupported Wasm global type".into()))?;
        let initial = WasmGlobalInitializer::Expression(
            Engine::lower_wasm_constant_expression(
                "wasm-global-initializer",
                ty,
                globals,
                global.init_expr.get_operators_reader(),
            )
            .map_err(|error| Error::Unsupported(error.to_string()))?,
        );
        if global.ty.shared {
            return Err(Error::Unsupported("unsupported shared Wasm global".into()));
        }
        globals.push(WasmGlobal {
            initial,
            mutable: global.ty.mutable,
        });
    }
    Ok(())
}

fn value_type(ty: ValType) -> Result<WasmType, Error> {
    WasmType::from_wasm(ty).ok_or_else(|| Error::Unsupported("unsupported Wasm value type".into()))
}

fn parse_error(error: wasmparser::BinaryReaderError) -> Error {
    Error::Parse(error.to_string())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod call_tests;
#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod export_call_tests;
#[cfg(test)]
mod float_tests;
#[cfg(test)]
mod integer_tests;
#[cfg(test)]
mod scalar_tests;
