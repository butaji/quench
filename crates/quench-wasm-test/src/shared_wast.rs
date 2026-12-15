//! Wast lifecycle on the shared VM. No legacy execution or scoring policy lives here.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use quench_runtime::{RootId, Runtime, WasmHostFunctionId, WasmInstance, WasmSignature, WasmValue};
use wasmparser::{ExternalKind, WasmFeatures};
use wast::{QuoteWat, WastExecute, WastInvoke};

use crate::wast_protocol::{LinkError, Outcome};
use crate::wast_values::shared_arg;
use quench_wasm::{Engine, Module, Validated};

#[path = "shared_wast/host.rs"]
mod host;
#[path = "shared_wast/link.rs"]
mod link;
#[path = "shared_wast/results.rs"]
mod results;
#[cfg(test)]
#[path = "shared_wast/tests.rs"]
mod tests;

pub use host::{EXECUTION_MODE_VARIABLE, mode_named};
use host::{SPECTEST_FUNCTIONS, ScriptHost, configure_execution_mode, spectest_module};

#[derive(Clone, Copy)]
enum Export {
    Wasm(ExternalKind, u32),
    Host(RootId),
}

// A failed replacement stays current: following invokes must never fall back
// to the last successful module. Named aliases share the same instance state.
enum Instance {
    Ready {
        module: Rc<Validated<Module<'static>>>,
        exports: HashMap<String, Export>,
        lowered: Option<WasmInstance>,
    },
    Unsupported(String),
}
type InstanceRef = Rc<RefCell<Instance>>;

struct Definition {
    name: Option<String>,
    module: Result<Rc<Validated<Module<'static>>>, String>,
}

pub(crate) struct Store {
    runtime: Runtime<ScriptHost>,
    current: Option<InstanceRef>,
    named: HashMap<String, InstanceRef>,
    definitions: Vec<Definition>,
    host_references: HashMap<u32, RootId>,
}

impl Store {
    pub(crate) fn new() -> Self {
        let mut runtime = Runtime::new(ScriptHost);
        configure_execution_mode(&mut runtime);
        let mut store = Self {
            runtime,
            current: None,
            named: HashMap::new(),
            definitions: Vec::new(),
            host_references: HashMap::new(),
        };
        let module = spectest_module();
        let mut instance = store.prepare(Rc::new(module)).unwrap_or_else(|_| {
            panic!("static spectest resources must instantiate on the shared VM")
        });
        let Instance::Ready { exports, .. } = &mut instance else {
            unreachable!()
        };
        for (index, (name, params)) in SPECTEST_FUNCTIONS.iter().enumerate() {
            let function = store
                .runtime
                .wasm_host_function(
                    name,
                    WasmHostFunctionId(index as u32),
                    WasmSignature {
                        params: params.to_vec(),
                        results: vec![],
                    },
                )
                .expect("static spectest host function");
            exports.insert((*name).into(), Export::Host(function));
        }
        store
            .named
            .insert("spectest".into(), Rc::new(RefCell::new(instance)));
        store
    }

    fn get_global(&mut self, module_name: Option<&str>, global_name: &str) -> Outcome<WasmValue> {
        let instance = match module_name {
            Some(name) => self.named.get(name),
            None => self.current.as_ref(),
        };
        let Some(instance) = instance else {
            return Outcome::Missing;
        };
        let mut instance = instance.borrow_mut();
        let Instance::Ready {
            module,
            exports,
            lowered,
        } = &mut *instance
        else {
            let Instance::Unsupported(error) = &*instance else {
                unreachable!()
            };
            return Outcome::Unimplemented(error.clone());
        };
        let Some(&Export::Wasm(ExternalKind::Global, index)) = exports.get(global_name) else {
            return Outcome::Missing;
        };
        let instance = match Self::instantiate_bindings(&mut self.runtime, module, lowered) {
            Ok(instance) => instance,
            Err(error) => return Outcome::Unimplemented(error),
        };
        match self.runtime.wasm_global(instance, index) {
            Ok(value) => Outcome::Values(vec![value]),
            Err(error) => Outcome::Unimplemented(error.to_string()),
        }
    }

    fn instantiate_bindings<'a>(
        runtime: &mut Runtime<ScriptHost>,
        module: &Validated<Module>,
        lowered: &'a mut Option<WasmInstance>,
    ) -> Result<&'a WasmInstance, String> {
        if lowered.is_none() {
            let lowered_module = module
                .lower_shared_module_for(runtime.execution_mode())
                .map_err(|error| error.to_string())?;
            *lowered = Some(
                runtime
                    .instantiate_wasm_module(&lowered_module)
                    .map_err(|error| error.to_string())?,
            );
        }
        Ok(lowered.as_ref().unwrap())
    }

    fn release_unreferenced(&mut self, previous: Option<InstanceRef>) {
        if let Some(previous) = previous.filter(|previous| Rc::strong_count(previous) == 1) {
            if let Instance::Ready { lowered, .. } = &mut *previous.borrow_mut() {
                if let Some(instance) = lowered.take() {
                    self.runtime.release_wasm(instance);
                }
            }
        }
    }

    fn host_reference(&mut self, id: u32) -> Option<quench_runtime::Value> {
        if let Some(&root) = self.host_references.get(&id) {
            return self.runtime.rooted_value(root);
        }
        // Script host tokens are opaque identities, never JS numeric values.
        let root = self.runtime.create_wasm_host_reference();
        self.host_references.insert(id, root);
        self.runtime.rooted_value(root)
    }

    fn argument(&mut self, arg: &wast::WastArg<'_>) -> Option<WasmValue> {
        match arg {
            wast::WastArg::Core(wast::core::WastArgCore::RefExtern(id)) => {
                Some(WasmValue::ExternRef(self.host_reference(*id)?))
            }
            wast::WastArg::Core(wast::core::WastArgCore::RefHost(id)) => {
                let value = self.host_reference(*id)?;
                self.runtime.internalize_wasm_reference(value).ok()
            }
            _ => shared_arg(arg),
        }
    }

    fn install(
        &mut self,
        name: Option<&str>,
        module: Result<Rc<Validated<Module<'static>>>, String>,
    ) -> Result<(), String> {
        let prepared = module.and_then(|module| {
            self.prepare(module).map_err(|error| match error {
                LinkError::Exception => "uncaught Wasm exception".into(),
                LinkError::Trap(error)
                | LinkError::Unsupported(error)
                | LinkError::Unlinkable(error) => error,
            })
        });
        let error = prepared.as_ref().err().cloned();
        let instance = Rc::new(RefCell::new(prepared.unwrap_or_else(Instance::Unsupported)));
        let previous_named =
            name.and_then(|name| self.named.insert(name.to_owned(), instance.clone()));
        let previous_current = self.current.replace(instance);
        self.release_unreferenced(previous_current);
        self.release_unreferenced(previous_named);
        error.map_or(Ok(()), Err)
    }

    pub(crate) fn instantiate_quote(
        &mut self,
        module: &mut QuoteWat<'_>,
        features: WasmFeatures,
    ) -> Result<(), String> {
        let name = module.name().map(|id| id.name().to_owned());
        let decoded = compile_quote(module, features).map(Rc::new);
        self.install(name.as_deref(), decoded)
    }

    pub(crate) fn define_quote(&mut self, module: &mut QuoteWat<'_>, features: WasmFeatures) {
        self.definitions.push(Definition {
            name: module.name().map(|id| id.name().to_owned()),
            module: compile_quote(module, features).map(Rc::new),
        });
    }

    pub(crate) fn instantiate_def(
        &mut self,
        instance: Option<&str>,
        module: Option<&str>,
        _features: WasmFeatures,
    ) -> Result<(), String> {
        let definition = match module {
            Some(name) => self
                .definitions
                .iter()
                .rev()
                .find(|d| d.name.as_deref() == Some(name)),
            None => self.definitions.last(),
        };
        let decoded = definition
            .map(|d| d.module.clone())
            .unwrap_or_else(|| Err("unknown module definition".into()));
        self.install(instance, decoded)
    }

    pub(crate) fn register(&mut self, name: &str, module: Option<&str>) -> Result<(), String> {
        let instance = match module {
            Some(name) => self.named.get(name),
            None => self.current.as_ref(),
        }
        .ok_or_else(|| "unknown module instance".to_owned())?;
        let result = match &*instance.borrow() {
            Instance::Ready { .. } => Ok(()),
            Instance::Unsupported(error) => Err(error.clone()),
        };
        let previous = self.named.insert(name.to_owned(), instance.clone());
        self.release_unreferenced(previous);
        result
    }

    pub(crate) fn run(
        &mut self,
        exec: &mut WastExecute<'_>,
        features: WasmFeatures,
    ) -> Outcome<WasmValue> {
        match exec {
            WastExecute::Invoke(invoke) => self.invoke(invoke),
            WastExecute::Get { module, global, .. } => {
                self.get_global(module.map(|id| id.name()), global)
            }
            WastExecute::Wat(wat) => {
                let bytes = match wat.encode() {
                    Ok(bytes) => bytes,
                    Err(error) => return Outcome::Unimplemented(error.to_string()),
                };
                match self.try_link(&bytes, features) {
                    Ok(()) => Outcome::Values(vec![]),
                    Err(LinkError::Exception) => Outcome::Exception,
                    Err(LinkError::Trap(error)) => Outcome::Trap(error.into()),
                    Err(LinkError::Unlinkable(error) | LinkError::Unsupported(error)) => {
                        Outcome::Unimplemented(error)
                    }
                }
            }
        }
    }

    pub(crate) fn invoke(&mut self, invoke: &WastInvoke<'_>) -> Outcome<WasmValue> {
        let Some(args) = invoke
            .args
            .iter()
            .map(|arg| self.argument(arg))
            .collect::<Option<Vec<_>>>()
        else {
            return Outcome::Unimplemented("unsupported shared Wasm argument type".into());
        };
        let instance = match invoke.module {
            Some(id) => self.named.get(id.name()),
            None => self.current.as_ref(),
        };
        let Some(instance) = instance else {
            return Outcome::Missing;
        };
        let mut instance = instance.borrow_mut();
        let Instance::Ready {
            module,
            exports,
            lowered,
        } = &mut *instance
        else {
            let Instance::Unsupported(error) = &*instance else {
                unreachable!()
            };
            return Outcome::Unimplemented(error.clone());
        };
        let Some(&export) = exports.get(invoke.name) else {
            return Outcome::Unimplemented(format!("unknown function export: {}", invoke.name));
        };
        call_export(
            &mut self.runtime,
            export,
            module,
            lowered,
            invoke.name,
            &args,
        )
    }
}

/// Encodes a wast module and validates it under `features`.
fn compile_quote(
    module: &mut QuoteWat<'_>,
    features: WasmFeatures,
) -> Result<Validated<Module<'static>>, String> {
    let bytes = module.encode().map_err(|error| error.to_string())?;
    Engine::new()
        .compile_with_features(&bytes, features)
        .map(Validated::into_owned)
        .map_err(|error| error.to_string())
}

/// Calls `export` (named `name` in the script) of an instance of `module` with `args`.
fn call_export(
    runtime: &mut Runtime<ScriptHost>,
    export: Export,
    module: &Rc<Validated<Module<'static>>>,
    lowered: &mut Option<WasmInstance>,
    name: &str,
    args: &[WasmValue],
) -> Outcome<WasmValue> {
    let result = match export {
        Export::Host(root) => runtime.invoke_wasm_host_function(root, args),
        Export::Wasm(ExternalKind::Func, index) => {
            let instance = match Store::instantiate_bindings(runtime, module, lowered) {
                Ok(instance) => instance,
                Err(error) => return Outcome::Unimplemented(error),
            };
            runtime.invoke_wasm_values(instance, index, args)
        }
        _ => {
            return Outcome::Unimplemented(format!("unknown function export: {name}"));
        }
    };
    match result {
        Ok(values) => Outcome::Values(values),
        Err(error) if error.wasm_exception().is_some() => Outcome::Exception,
        Err(error) => match error.wasm_trap() {
            Some(_) => Outcome::Trap(error.to_string().into()),
            None => Outcome::Unimplemented(format!("shared execution failed: {error}")),
        },
    }
}
