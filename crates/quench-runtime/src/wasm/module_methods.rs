//! `WasmModule`: its declared types, imports, exports and functions as an embedder reads them.

use super::*;

impl WasmModule {
    /// Source type-index facts, shared by every entry and instance of this module.
    #[inline]
    pub fn types(&self) -> &WasmTypes {
        &self.signatures.declarations
    }

    /// Attach the validated start entry to immutable module facts.
    /// Instantiation executes it after active segments, before publishing the instance.
    pub fn with_start(mut self, index: u32) -> Result<Self, Diagnostic> {
        let signature = self.signatures.get(index as usize).ok_or_else(|| {
            Diagnostic::unsupported("wasm-start", "Wasm start function out of bounds")
        })?;
        if !signature.params.is_empty() || !signature.results.is_empty() {
            return Err(Diagnostic::unsupported(
                "wasm-start",
                "Wasm start function must have type [] -> []",
            ));
        }
        self.start = Some(index);
        Ok(self)
    }

    /// Imports in table-index order, derived from the table declarations.
    #[inline]
    pub fn table_imports(&self) -> impl Iterator<Item = &WasmImportName> {
        self.tables
            .iter()
            .filter_map(|table| match &table.initializer {
                WasmTableInitializer::Import(name) => Some(name),
                WasmTableInitializer::Reference(_) => None,
            })
    }

    /// Import order is derived from declaration indices, independent of resource kind.
    #[inline]
    pub fn imports(&self) -> Vec<&WasmImportName> {
        self.import_kinds()
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    }

    /// Imports in declaration order, each with the kind of external value it requires.
    pub fn import_kinds(&self) -> Vec<(&WasmImportName, wasmparser::ExternalKind)> {
        let mut imports: Vec<_> = import_names(
            self.signatures.imports(),
            &self.globals,
            &self.memories,
            &self.tables,
            &self.tags,
        )
        .collect();
        imports.sort_by_key(|(name, _)| name.index);
        imports
    }

    /// Attach the export section's entries in declaration order.
    #[inline]
    pub fn with_exports(mut self, exports: Vec<WasmExport>) -> Self {
        self.exports = exports.into();
        self
    }

    /// Attach the module's custom sections in module order.
    #[inline]
    pub fn with_custom_sections(mut self, sections: Vec<WasmCustomSection>) -> Self {
        self.custom_sections = sections.into();
        self
    }

    /// The contents of the custom sections named `name`, in module order.
    #[inline]
    pub fn custom_sections_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> {
        self.custom_sections
            .iter()
            .filter(move |section| &*section.name == name)
            .map(|section| &*section.bytes)
    }

    #[inline]
    pub fn exports(&self) -> &[WasmExport] {
        &self.exports
    }

    #[inline]
    pub fn residual(&self) -> &ResidualProgram {
        &self.program
    }

    #[inline]
    pub fn function(&self, index: u32) -> Option<WasmFunction> {
        self.signatures.get(index as usize)?;
        Some(WasmFunction {
            module: self.clone(),
            entry: index,
        })
    }
}
