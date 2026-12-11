use quench_runtime::{NativeProgramNamespace, NativeSourceCompilation, ResidualProgram};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

/// The native units one case emits: their exports and objects, and the catalog text that binds them.
pub(super) struct Build<'a> {
    pub(super) root: &'a Path,
    /// The next unit index; the entry is unit 0 and the others number from 1.
    pub(super) count: usize,
    pub(super) exports: BTreeSet<String>,
    pub(super) objects: Vec<PathBuf>,
    pub(super) catalog: String,
    pub(super) binders: String,
    pub(super) module_binders: String,
    pub(super) source_binders: String,
    errors: String,
}

impl<'a> Build<'a> {
    pub(super) fn new(root: &'a Path) -> Self {
        Self {
            root,
            count: 1,
            exports: BTreeSet::new(),
            objects: Vec::new(),
            catalog: String::new(),
            binders: String::new(),
            module_binders: String::new(),
            source_binders: String::new(),
            errors: String::new(),
        }
    }

    /// Lower one program to a native unit: its object, its metadata file, and its `source` literal.
    fn unit(
        &mut self,
        program: &ResidualProgram,
        index: usize,
        namespace: Option<&NativeProgramNamespace>,
    ) -> Result<(String, String, String), String> {
        let root = self.root;
        program.freeze_native_diagnostics();
        let label = format!("test262_linked_{index}");
        let module = quench_layers::engine::lower_native_js_module(program, &label)?;
        let symbol = module.entry_table_symbol().to_owned();
        for f in &module.functions {
            if let quench_layers::engine::NativeFunction::Import { name, .. } = f {
                self.exports.insert(name.clone());
            }
        }
        let object = root.join(format!("unit_{index}.o"));
        fs::write(
            &object,
            quench_layers::engine::emit_native_module(&label, module.functions, module.data)?,
        )
        .map_err(|e| e.to_string())?;
        self.objects.push(object);
        let metadata = root.join(format!("unit_{index}.bin"));
        if let Some(namespace) = namespace {
            fs::write(&metadata, namespace.encode_with_external_source(program)?)
                .map_err(|e| e.to_string())?;
        } else {
            program.write_binary(&metadata)?;
        }
        let source = source_literal(program, namespace, root, index)?;
        Ok((metadata.to_str().unwrap().into(), symbol, source))
    }

    /// Emit the entry program as unit 0 and open the catalog that binds every unit.
    pub(super) fn entry(&mut self, entry: &ResidualProgram) -> Result<(), String> {
        let (entry_metadata, entry_symbol, _) = self.unit(entry, 0, None)?;
        self.catalog = format!(
            "quench_runtime::linked_native_sources!{{host quench_test262::Test262RuntimeHost; entry bind_entry: entry_table => ({entry_symbol:?},{entry_metadata:?}); resolver resolve {{\n"
        );
        Ok(())
    }

    pub(super) fn harness_units(
        &mut self,
        scripts: &[ResidualProgram],
        namespace: &NativeProgramNamespace,
    ) -> Result<(), String> {
        for (i, script) in scripts.iter().enumerate() {
            let index = self.count;
            let (meta, symbol, source) = self.unit(script, index, Some(namespace))?;
            let key = format!("<linked-harness:{i}>");
            writeln!(
                self.catalog,
                "unit_{index}_table => ({symbol:?},{meta:?},{key:?},[],source {source}),"
            )
            .unwrap();
            writeln!(self.binders,"unsafe{{resolve(&namespace,{key:?},&[])}}.map_err(source_error)?.ok_or(\"missing harness\")?,").unwrap();
            self.count += 1;
        }
        Ok(())
    }

    pub(super) fn module_units(
        &mut self,
        modules: &[(quench_runtime::ModuleSource, ResidualProgram)],
        namespace: &NativeProgramNamespace,
    ) -> Result<(), String> {
        for (i, (module, program)) in modules.iter().enumerate() {
            let index = self.count;
            let (meta, symbol, source) = self.unit(program, index, Some(namespace))?;
            let key = format!("<linked-module:{i}>");
            writeln!(
                self.catalog,
                "unit_{index}_table => ({symbol:?},{meta:?},{key:?},[],source {source}),"
            )
            .unwrap();
            writeln!(self.module_binders,"unsafe{{resolve(&namespace,{key:?},&[])}}.map_err(source_error)?.ok_or(\"missing module\")?,").unwrap();
            self.count += 1;
            self.module_source(module, &format!("module_{i}.input"))?;
        }
        Ok(())
    }

    /// Write a module's exact input beside the unit and bind it as a module source.
    pub(super) fn module_source(
        &mut self,
        module: &quench_runtime::ModuleSource,
        file_name: &str,
    ) -> Result<(), String> {
        let file = self.root.join(file_name);
        fs::write(&file, module.bytes()).map_err(|e| e.to_string())?;
        writeln!(
            self.source_binders,
            "quench_runtime::ModuleSource::from_bytes({:?},include_bytes!({:?}).to_vec()),",
            module.name,
            file.to_str().unwrap()
        )
        .unwrap();
        Ok(())
    }

    /// Emit each source request: a program joins the catalog, a syntax error becomes a catalog error.
    pub(super) fn source_units(
        &mut self,
        requests: BTreeMap<quench_runtime::NativeSourceKey, NativeSourceCompilation>,
        namespace: &NativeProgramNamespace,
    ) -> Result<(), String> {
        for (key, compilation) in requests {
            let parts = key
                .parts()
                .map(|p| format!("{p:?}"))
                .collect::<Vec<_>>()
                .join(",");
            match compilation {
                NativeSourceCompilation::Program(program) => {
                    let index = self.count;
                    let (meta, symbol, source) = self.unit(&program, index, Some(namespace))?;
                    writeln!(
                        self.catalog,
                        "unit_{index}_table => ({symbol:?},{meta:?},{:?},[{parts}],source {source}),",
                        key.name()
                    )
                    .unwrap();
                    self.count += 1;
                }
                NativeSourceCompilation::SyntaxError(message) => {
                    writeln!(self.errors, "({:?},[{parts}]) => {message:?},", key.name()).unwrap();
                }
            }
        }
        Ok(())
    }

    /// Close the catalog: its error table, the ABI assertion, and the semantic exports unless the
    /// SDK provides them.
    pub(super) fn close(&mut self, sdk_provides_semantic_exports: bool) {
        writeln!(self.catalog, "}} errors {{{}}}}}", self.errors).unwrap();
        writeln!(
            self.catalog,
            "const _:()=assert!(quench_runtime::ResidualProgram::RUNTIME_ABI_FINGERPRINT=={:#x});",
            ResidualProgram::RUNTIME_ABI_FINGERPRINT
        )
        .unwrap();
        if !sdk_provides_semantic_exports {
            let operations = self
                .exports
                .iter()
                .map(|name| format!("{name:?}"))
                .collect::<Vec<_>>()
                .join(",");
            writeln!(self.catalog,"quench_runtime::export_native_js_operations!(quench_test262::Test262RuntimeHost,semantic_exports,[{operations}]);").unwrap();
        }
    }
}

/// The `source` the emitted unit gives: `Some(include_str!(..))` of the program's source, written
/// beside the unit, when the unit has a namespace and the program has a source; else `None`.
fn source_literal(
    program: &ResidualProgram,
    namespace: Option<&NativeProgramNamespace>,
    root: &Path,
    index: usize,
) -> Result<String, String> {
    if namespace.is_none() {
        return Ok("None".into());
    }
    let Some(text) = program.source_text() else {
        return Ok("None".into());
    };
    let path = root.join(format!("unit_{index}.source"));
    fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(format!("Some(include_str!({:?}))", path.to_str().unwrap()))
}
