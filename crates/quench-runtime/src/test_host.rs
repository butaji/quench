//! The host most unit tests run under.
//!
//! The VM is generic over its `Host`, so every host type compiles the interpreter, its lane
//! handlers and the native API once more. With a type per test the unit-test build reached
//! 13.7 GB of compiler memory (49 host types, TOD-182). Tests instead describe their host as
//! data on this one type: the natives it installs, its install hook, the globals and modules
//! it provides, and any state its natives keep. Hosts whose behavior is a trait method this
//! type does not carry (promise lifecycle observers, compiled-program caches, Wasm imports,
//! snapshot resume) keep their own types.

use std::any::Any;
use std::cell::{Ref, RefCell};
use std::rc::Rc;

use crate::host::{Host, HostGlobal, HostProfile, ModuleLoadError, ModuleSource};
use crate::{CapabilityId, HostFunction, NativeContext, RootedError};

/// A test host's install step (`Host::initialize`).
pub type Install = fn(&mut NativeContext<'_>) -> Result<(), RootedError>;

/// A test host's dynamic-import resolution (`Host::resolve_dynamic_import`), by specifier.
pub type Resolve = Rc<dyn Fn(&str) -> Result<Option<ModuleSource>, ModuleLoadError>>;

/// The `$262` global as the Test262 host provides it: realms and the IsHTMLDDA object.
const TEST262_GLOBALS: &[HostGlobal] = &[
    HostGlobal {
        name: "$262",
        capability: CapabilityId::CreateRealm,
    },
    HostGlobal {
        name: "$262",
        capability: CapabilityId::IsHTMLDDA,
    },
];

/// A unit test's host. Clones share what it wrote and its state, so a test keeps a clone
/// to read them after the runtime takes the host.
#[derive(Clone)]
pub struct TestHost {
    lines: Rc<RefCell<Vec<String>>>,
    profile: HostProfile,
    globals: &'static [HostGlobal],
    functions: &'static [HostFunction],
    install: Option<Install>,
    resolve: Option<Resolve>,
    module_source: Option<fn(&ModuleSource) -> bool>,
    wasm_validation: Option<fn(&mut Self, &[u8], crate::ExecutionMode) -> bool>,
    state: Rc<dyn Any>,
    #[cfg(feature = "native-execution")]
    native_lookup: Option<Rc<NativeLookup>>,
}

#[cfg(feature = "native-execution")]
type NativeLookup =
    dyn Fn(&str, &[&str]) -> Result<Option<crate::NativeJsProgram>, crate::NativeSourceError>;

impl Default for TestHost {
    fn default() -> Self {
        Self {
            lines: Rc::default(),
            profile: HostProfile::standard(),
            globals: &[],
            functions: &[],
            install: None,
            resolve: None,
            module_source: None,
            wasm_validation: None,
            state: Rc::new(()),
            #[cfg(feature = "native-execution")]
            native_lookup: None,
        }
    }
}

impl TestHost {
    pub fn with_native_programs(
        self,
        lookup: impl Fn(
            &str,
            &[&str],
        ) -> Result<Option<crate::NativeJsProgram>, crate::NativeSourceError>
        + 'static,
    ) -> Self {
        Self {
            native_lookup: Some(Rc::new(lookup)),
            ..self
        }
    }

    /// A host that writes into `lines`.
    pub fn writing_to(lines: Rc<RefCell<Vec<String>>>) -> Self {
        Self {
            lines,
            ..Self::default()
        }
    }

    /// Also provide `$262`, through which the Test262 harness creates realms.
    pub fn with_test262(self) -> Self {
        Self {
            globals: TEST262_GLOBALS,
            ..self
        }
    }

    /// Provide no host globals.
    pub fn without_globals(self) -> Self {
        Self {
            globals: &[],
            ..self
        }
    }

    /// Run no lane bodies: the host exercises none (`HostProfile::without_lane`).
    pub fn without_lane(self) -> Self {
        Self {
            profile: HostProfile::without_lane(),
            ..self
        }
    }

    /// Install `functions` as the host's natives (`Host::functions`).
    pub fn with_natives(self, functions: &'static [HostFunction]) -> Self {
        Self { functions, ..self }
    }

    /// Run `install` when the runtime initializes the host (`Host::initialize`).
    pub fn with_install(self, install: Install) -> Self {
        Self {
            install: Some(install),
            ..self
        }
    }

    /// Resolve dynamic imports by specifier through `resolve`.
    pub fn with_modules(
        self,
        resolve: impl Fn(&str) -> Result<Option<ModuleSource>, ModuleLoadError> + 'static,
    ) -> Self {
        Self {
            resolve: Some(Rc::new(resolve)),
            ..self
        }
    }

    /// Answer `Host::has_module_source` through `module_source`.
    pub fn with_module_sources(self, module_source: fn(&ModuleSource) -> bool) -> Self {
        Self {
            module_source: Some(module_source),
            ..self
        }
    }

    pub fn with_wasm_validation(
        self,
        validate: fn(&mut Self, &[u8], crate::ExecutionMode) -> bool,
    ) -> Self {
        Self {
            wasm_validation: Some(validate),
            ..self
        }
    }

    /// Share `state` with the host's natives (`state`).
    pub fn with_state<T: 'static>(self, state: Rc<T>) -> Self {
        Self { state, ..self }
    }

    /// The state `with_state` shared, as the type it was given.
    pub fn state<T: 'static>(&self) -> Rc<T> {
        Rc::clone(&self.state)
            .downcast::<T>()
            .expect("test host state of the type its natives read")
    }

    /// The lines the host has written.
    pub fn lines(&self) -> Ref<'_, Vec<String>> {
        self.lines.borrow()
    }
}

impl Host for TestHost {
    fn profile(&self) -> HostProfile {
        self.profile
    }
    fn validate_wasm(&mut self, bytes: &[u8], mode: crate::ExecutionMode) -> bool {
        self.wasm_validation
            .is_some_and(|validate| validate(self, bytes, mode))
    }
    #[cfg(feature = "native-execution")]
    fn kept_native_program(
        &mut self,
        name: &str,
        parts: &[&str],
    ) -> Result<Option<crate::NativeJsProgram>, crate::NativeSourceError> {
        match &self.native_lookup {
            Some(lookup) => lookup(name, parts),
            None => Ok(None),
        }
    }

    fn write_line(&mut self, text: &str) {
        self.lines.borrow_mut().push(text.to_owned());
    }

    fn clock_millis(&mut self) -> f64 {
        0.0
    }

    fn globals(&self) -> &'static [HostGlobal] {
        self.globals
    }

    fn functions(&self) -> &[HostFunction] {
        self.functions
    }

    fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        match context.host_as::<Self>().install {
            Some(install) => install(context),
            None => Ok(()),
        }
    }

    fn resolve_dynamic_import(
        &mut self,
        _referrer: &str,
        specifier: &str,
    ) -> Result<Option<ModuleSource>, ModuleLoadError> {
        match &self.resolve {
            Some(resolve) => resolve(specifier),
            None => Ok(None),
        }
    }

    fn has_module_source(&self, module: &ModuleSource) -> bool {
        self.module_source
            .is_some_and(|module_source| module_source(module))
    }
}

/// Runs `run` on a thread with the stack the runtime is made for (`WORKER_STACK_SIZE`): the
/// default test thread's 2 MiB overflows on unoptimized frames before the stack guard fires.
pub fn on_worker_stack<R: Send>(run: impl FnOnce() -> R + Send) -> R {
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new().stack_size(crate::WORKER_STACK_SIZE);
        worker
            .spawn_scoped(scope, run)
            .unwrap()
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// The lines `source` prints, run to completion under a host that writes them.
pub fn printed(source: &str, file: &str) -> Vec<String> {
    printed_program(&crate::Engine::specialize(source, file).unwrap())
}

/// The lines `program` prints, run to completion in a fresh VM under a host that writes them.
pub fn printed_program(program: &crate::ResidualProgram) -> Vec<String> {
    let lines = Rc::new(RefCell::new(Vec::new()));
    let mut vm = crate::vm::Vm::new(TestHost::writing_to(lines.clone()));
    vm.execute(program).unwrap();
    lines.take()
}
