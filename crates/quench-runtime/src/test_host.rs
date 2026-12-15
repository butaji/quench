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
use std::path::Path;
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

/// A fixture of an output corpus: a `.js`, `.ts` or `.mts` file, its source (prelude first), the
/// lines it must print, and every `// key: value` line of its text.
pub struct Fixture {
    pub name: String,
    pub source: String,
    pub expected: Vec<String>,
    pub headers: Vec<(String, String)>,
}

impl Fixture {
    /// The names of its `// forms: a, b` line, if it has one.
    pub fn forms(&self) -> Option<Vec<&str>> {
        let (_, names) = self.headers.iter().find(|(key, _)| key == "forms")?;
        Some(names.split(", ").collect())
    }
}

/// The fixtures in `dir`, sorted by name. A `.ts` file is a TypeScript script and a `.mts` file a
/// TypeScript module. A `// prelude: <name>` line prepends `dir/preludes/<name>.js`, and a
/// `// repeat: N value` line expects N copies of `value`.
pub fn fixtures(dir: &Path) -> Vec<Fixture> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file() && is_fixture_extension(path))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            let (body, expected) = split_expectations(&text);
            let headers: Vec<(String, String)> = text
                .lines()
                .filter_map(|line| line.strip_prefix("// ")?.split_once(": "))
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect();
            let source = match headers.iter().find(|(key, _)| key == "prelude") {
                Some((_, prelude)) => {
                    let file = dir.join("preludes").join(format!("{prelude}.js"));
                    std::fs::read_to_string(file).unwrap() + &body
                }
                None => body,
            };
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            Fixture {
                name,
                source,
                expected,
                headers,
            }
        })
        .collect()
}

fn is_fixture_extension(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|ext| ext.to_str()),
        Some("js" | "ts" | "mts")
    )
}

/// Splits a fixture's text into its source and the lines its trailing `// expect:` lines name.
fn split_expectations(text: &str) -> (String, Vec<String>) {
    const PREFIX: &str = "// expect:";
    const REPEAT: &str = "// repeat: ";
    let body = text.strip_suffix('\n').unwrap_or(text);
    let lines: Vec<&str> = body.split('\n').collect();
    let start = lines
        .iter()
        .rposition(|line| !line.starts_with(PREFIX) && !line.starts_with(REPEAT))
        .map_or(0, |i| i + 1);
    let mut expected = Vec::new();
    for &line in &lines[start..] {
        if let Some(repeat) = line.strip_prefix(REPEAT) {
            let (count, value) = repeat.split_once(' ').unwrap();
            expected.extend(std::iter::repeat_n(
                value.to_owned(),
                count.parse().unwrap(),
            ));
        } else {
            let value = &line[PREFIX.len()..];
            expected.push(value.strip_prefix(' ').unwrap_or(value).to_owned());
        }
    }
    (lines[..start].join("\n"), expected)
}
