//! Instantiation on the shared VM: what a module's sections establish before it is lowered,
//! how its imports resolve to live exports, and the link of a module that is not kept.

use wasmparser::{Encoding, Parser, Payload};

use super::*;

/// What a module's sections establish before it is lowered.
#[derive(Default)]
struct ModuleScan {
    /// Whether instantiation has state beyond the stateless path: memories, tables, segments,
    /// imports, tags or a start function.
    has_instance_state: bool,
    declaration_types: quench_runtime::WasmTypes,
    exports: HashMap<String, Export>,
}

fn unsupported(error: impl std::fmt::Display) -> LinkError {
    LinkError::Unsupported(error.to_string())
}

fn scan_module(module: &Module<'static>) -> Result<ModuleScan, LinkError> {
    let mut scan = ModuleScan::default();
    for payload in Parser::new(0).parse_all(module.bytes()) {
        scan.admit(payload.map_err(unsupported)?)?;
    }
    Ok(scan)
}

impl ModuleScan {
    fn admit(&mut self, payload: Payload<'_>) -> Result<(), LinkError> {
        match payload {
            Payload::TypeSection(reader) => self.admit_types(reader),
            Payload::ElementSection(reader) => self.admit_elements(reader),
            // Preserve initializer admission on the lazy, stateless path.
            Payload::GlobalSection(reader) if !self.has_instance_state => {
                self.admit_globals(reader)
            }
            // Stateful modules lower all declarations together, including imports.
            Payload::GlobalSection(_) => Ok(()),
            Payload::MemorySection(_)
            | Payload::TableSection(_)
            | Payload::ImportSection(_)
            | Payload::TagSection(_)
            | Payload::DataSection(_)
            | Payload::StartSection { .. } => {
                self.has_instance_state = true;
                Ok(())
            }
            Payload::ExportSection(reader) => self.admit_exports(reader),
            Payload::Version {
                encoding: Encoding::Module,
                ..
            }
            | Payload::FunctionSection(_)
            | Payload::CodeSectionStart { .. }
            | Payload::CodeSectionEntry(_)
            | Payload::DataCountSection { .. }
            | Payload::CustomSection(_)
            | Payload::End(_) => Ok(()),
            _ => Err(LinkError::Unsupported(
                "unsupported shared Wasm module state, imports or section".into(),
            )),
        }
    }

    fn admit_types(&mut self, reader: wasmparser::TypeSectionReader<'_>) -> Result<(), LinkError> {
        self.declaration_types = quench_runtime::WasmTypes::from_groups(
            reader
                .into_iter()
                .collect::<Result<Vec<_>, _>>()
                .map_err(unsupported)?,
        );
        Ok(())
    }

    fn admit_elements(
        &mut self,
        reader: wasmparser::ElementSectionReader<'_>,
    ) -> Result<(), LinkError> {
        for element in reader {
            let element = element.map_err(unsupported)?;
            self.has_instance_state |= !matches!(element.kind, wasmparser::ElementKind::Declared);
        }
        Ok(())
    }

    fn admit_globals(&self, reader: wasmparser::GlobalSectionReader<'_>) -> Result<(), LinkError> {
        quench_wasm::decode_globals(reader, &mut Vec::new(), &self.declaration_types)
            .map_err(unsupported)
    }

    fn admit_exports(
        &mut self,
        reader: wasmparser::ExportSectionReader<'_>,
    ) -> Result<(), LinkError> {
        for export in reader {
            let export = export.map_err(unsupported)?;
            self.exports.insert(
                export.name.to_owned(),
                Export::Wasm(export.kind, export.index),
            );
        }
        Ok(())
    }
}

impl Store {
    pub(super) fn prepare(&mut self, module: Rc<Module<'static>>) -> Result<Instance, LinkError> {
        let scan = scan_module(&module)?;
        // State and start functions are instantiated now, not on first invoke.
        // Keep the preexisting lazy path for modules without memory, table or segment state until their
        // remaining unsupported operators are ported.
        let lowered = if scan.has_instance_state {
            let definition = module
                .lower_shared_module_for(self.runtime.execution_mode())
                .map_err(unsupported)?;
            Some(self.instantiate_definition(&definition)?)
        } else {
            None
        };
        Ok(Instance::Ready {
            module,
            exports: scan.exports,
            lowered,
        })
    }

    fn instantiate_definition(
        &mut self,
        definition: &quench_runtime::WasmModule,
    ) -> Result<WasmInstance, LinkError> {
        let mut roots = Vec::new();
        let result = self.link_imports(definition, &mut roots).and_then(|()| {
            self.runtime
                .instantiate_wasm_module_with_imports(definition, &roots)
                .map_err(|error| {
                    if error.wasm_exception().is_some() {
                        LinkError::Exception
                    } else if error.wasm_trap().is_some() {
                        LinkError::Trap(error.to_string())
                    } else if error.wasm_link_error().is_some() {
                        LinkError::Unlinkable(error.to_string())
                    } else {
                        LinkError::Unsupported(error.to_string())
                    }
                })
        });
        for root in roots {
            self.runtime.release_root(root);
        }
        result
    }

    /// Roots each import of `definition` in declaration order.
    fn link_imports(
        &mut self,
        definition: &quench_runtime::WasmModule,
        roots: &mut Vec<RootId>,
    ) -> Result<(), LinkError> {
        for name in definition.imports() {
            roots.push(self.import_root(name)?);
        }
        Ok(())
    }

    fn import_root(&mut self, name: &quench_runtime::WasmImportName) -> Result<RootId, LinkError> {
        let source = self.named.get(&name.module).cloned().ok_or_else(|| {
            LinkError::Unlinkable(format!("unknown import module: {}", name.module))
        })?;
        let mut source = source.borrow_mut();
        let Instance::Ready {
            module,
            exports,
            lowered,
        } = &mut *source
        else {
            return Err(LinkError::Unlinkable(
                "import module has no valid instance".into(),
            ));
        };
        let Some(&export) = exports.get(&name.name) else {
            return Err(LinkError::Unlinkable(format!(
                "unknown import: {}",
                name.name
            )));
        };
        let value = match export {
            Export::Host(root) => match self.runtime.rooted_value(root) {
                Some(value) => value,
                None => return Err(LinkError::Unlinkable("invalid host function root".into())),
            },
            Export::Wasm(kind, index) => {
                let instance = Self::instantiate_bindings(&mut self.runtime, module, lowered)
                    .map_err(LinkError::Unsupported)?;
                self.imported_export(kind, instance, index)?
            }
        };
        Ok(self.runtime.root(value))
    }

    /// The identity of export `index` of `kind` in an instance, as an import.
    fn imported_export(
        &mut self,
        kind: ExternalKind,
        instance: &WasmInstance,
        index: u32,
    ) -> Result<quench_runtime::Value, LinkError> {
        let value = match kind {
            ExternalKind::Func => self.runtime.wasm_function(instance, index),
            ExternalKind::Table => self.runtime.wasm_table(instance, index),
            ExternalKind::Memory => self.runtime.wasm_memory(instance, index),
            ExternalKind::Global => self.runtime.wasm_global_binding(instance, index),
            ExternalKind::Tag => self.runtime.wasm_tag(instance, index),
            _ => return Err(LinkError::Unlinkable("incompatible import type".into())),
        };
        value.map_err(|error| LinkError::Unlinkable(error.to_string()))
    }

    pub(crate) fn try_link(
        &mut self,
        bytes: &[u8],
        features: WasmFeatures,
    ) -> Result<(), LinkError> {
        match quench_wasm::inspect_binary_with(bytes, features) {
            quench_wasm::ModuleStatus::Valid => {}
            quench_wasm::ModuleStatus::ParseError(error)
            | quench_wasm::ModuleStatus::ValidateError(error) => {
                return Err(LinkError::Unsupported(format!(
                    "invalid instantiation input: {error}"
                )));
            }
        }
        let instance = self.prepare(Rc::new(Module::from_validated(bytes.to_vec())))?;
        if let Instance::Ready {
            lowered, module, ..
        } = instance
        {
            let instance = match lowered {
                Some(instance) => instance,
                None => {
                    let definition = module
                        .lower_shared_module_for(self.runtime.execution_mode())
                        .map_err(|error| LinkError::Unsupported(error.to_string()))?;
                    self.instantiate_definition(&definition)?
                }
            };
            self.runtime.release_wasm(instance);
        }
        Ok(())
    }
}
