use std::io::{self, Write};

/// A host's WebAssembly frontend: the two operations the `WebAssembly` namespace runs, with
/// the host's own resident-page policy. A JS-only host leaves it uninstalled, so a compiled
/// image links neither the decoder nor the validator.
#[derive(Clone, Copy)]
pub struct WasmFrontend {
    /// Validate a binary without producing executable code.
    pub validate: fn(&[u8], crate::ExecutionMode) -> bool,
    /// Decode, validate and lower a binary for `mode`.
    pub compile: fn(&[u8], crate::ExecutionMode) -> Result<crate::WasmModule, String>,
}

/// A frozen source failure is distinct from an incompatible native image.
#[cfg(feature = "native-execution")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeSourceError {
    InvalidImage(String),
    Syntax(String),
}

#[cfg(feature = "native-execution")]
impl From<String> for NativeSourceError {
    fn from(message: String) -> Self {
        Self::InvalidImage(message)
    }
}

#[cfg(feature = "native-execution")]
impl From<&str> for NativeSourceError {
    fn from(message: &str) -> Self {
        Self::InvalidImage(message.to_owned())
    }
}

#[cfg(feature = "native-execution")]
impl std::fmt::Display for NativeSourceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidImage(message) | Self::Syntax(message) => formatter.write_str(message),
        }
    }
}

/// Opaque operation index owned by the embedding's host-function table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WasmHostFunctionId(pub u32);

/// Bit-exact scalars and generation-checked references at the host boundary.
/// Reference handles borrowed for a call expire when that call returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmHostValue {
    I32(i32),
    I64(i64),
    F32(u32),
    F64(u64),
    V128(u128),
    FuncRef(Option<crate::RootId>),
    ExternRef(Option<crate::RootId>),
    GcRef(Option<crate::RootId>),
}

/// Stable capability identifiers used at the VM/host boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum CapabilityId {
    WriteLine = 1,
    ClockMillis = 2,
    Done = 3,
    CreateRealm = 4,
    IsHTMLDDA = 5,
    WriteErr = 6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostGlobal {
    pub name: &'static str,
    pub capability: CapabilityId,
}

/// A host-resolved source unit. The VM owns parsing, module semantics, and
/// execution; the host supplies only source identity and bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleSource {
    pub name: String,
    /// Host-selected syntax; annotations never establish runtime value facts.
    pub typescript: bool,
    /// The text the VM compiles, shared: a resolved module is kept and handed out once per
    /// import that names it, and copying its text each time had cost a large bundle's
    /// whole text per import (vite npm scenario: 250 copies of a 1.36 MB module).
    pub source: std::sync::Arc<str>,
    /// The module's bytes when they are not `source`'s UTF-8: a file that is not
    /// UTF-8, or a host interop wrapper that keeps the bytes it wraps. Absent, the
    /// bytes are `source` itself, so a module's text is never held twice.
    pub original_bytes: Option<std::sync::Arc<[u8]>>,
}

impl ModuleSource {
    /// A module whose bytes are its source text.
    pub fn text(name: impl Into<String>, source: impl Into<std::sync::Arc<str>>) -> Self {
        Self {
            name: name.into(),
            source: source.into(),
            original_bytes: None,
            typescript: false,
        }
    }

    /// A module read as bytes: its source is their UTF-8 decoding, with replacement
    /// characters where they are not UTF-8, and the bytes are kept only then.
    pub fn from_bytes(name: impl Into<String>, bytes: Vec<u8>) -> Self {
        match String::from_utf8(bytes) {
            Ok(source) => Self::text(name, source),
            Err(error) => {
                let bytes = error.into_bytes();
                let source = String::from_utf8_lossy(&bytes).into();
                Self {
                    name: name.into(),
                    source,
                    original_bytes: Some(bytes.into()),
                    typescript: false,
                }
            }
        }
    }

    pub fn with_typescript(mut self, typescript: bool) -> Self {
        self.typescript = typescript;
        self
    }

    pub fn compilation_goal(&self) -> &'static str {
        if self.typescript {
            crate::STATIC_TYPESCRIPT_MODULE_GOAL
        } else {
            crate::STATIC_MODULE_GOAL
        }
    }

    /// The module's bytes, as an import with `type: "bytes"` reads them.
    pub fn bytes(&self) -> &[u8] {
        self.original_bytes
            .as_deref()
            .unwrap_or(self.source.as_bytes())
    }
}

/// An opaque host execution context captured by a Promise reaction or
/// thenable-assimilation job. The VM carries it through the job lifecycle but
/// never interprets it. Hosts number contexts below `u64::MAX`, which a promise
/// record keeps for "no context" (`heap::StoredHostContext`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HostExecutionContext(pub u64);

pub use interface::{CallbackSurface, Host, HostIntrinsic, HostProfile};

/// Which edge of a native compilation (`before_native_compilation` / `after_native_compilation`)
/// is invoking the default process boundary hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeCompilationBoundary {
    Before,
    After,
}

/// Process memory policy for hosts using the default collection hook.
/// An embedding that supplies its own hook retains full control.
static DEFAULT_COLLECTION: std::sync::OnceLock<fn(crate::MemoryPolicy)> = std::sync::OnceLock::new();

/// Default action at native compilation boundaries for hosts that do not override those hooks.
static DEFAULT_NATIVE_COMPILATION: std::sync::OnceLock<fn(NativeCompilationBoundary)> =
    std::sync::OnceLock::new();

/// The end of one of the entry's one-time phases. Every front end (JS, Lua, Wasm) ends the same
/// phases at the same points, and the process's default action (`set_default_phase_end`)
/// decides what leaves memory there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseEnd {
    /// The first program is prepared. Its realm and host have yet to be installed.
    /// A bootstrap can still request a separate entry compilation after boot.
    ProgramPrepared,
    /// The realm's builtins are built; the host's start begins.
    RealmBuilt,
    /// The host and realm are built; the entry's compilation begins.
    Boot,
    /// The entry is compiled and its realm built; its run begins.
    EntryCompiled,
}

/// Default action at the entry's phase ends.
static DEFAULT_PHASE_END: std::sync::OnceLock<fn(PhaseEnd)> = std::sync::OnceLock::new();

/// Install the default phase-end action once, before starting the first runtime.
pub fn set_default_phase_end(action: fn(PhaseEnd)) {
    let _ = DEFAULT_PHASE_END.set(action);
}

/// One of the entry's phases ended: run the process's default action, if one is installed.
pub fn phase_end(end: PhaseEnd) {
    if let Some(action) = DEFAULT_PHASE_END.get() {
        action(end);
    }
}

/// Install the default collection action once, before starting the first runtime.
pub fn set_default_collection_boundary(action: fn(crate::MemoryPolicy)) {
    let _ = DEFAULT_COLLECTION.set(action);
}

/// Install the default native compilation action once, before starting the first runtime.
pub fn set_default_native_compilation_boundary(action: fn(NativeCompilationBoundary)) {
    let _ = DEFAULT_NATIVE_COMPILATION.set(action);
}

/// The host's associated functions, taken once when the VM is built for a host type, so the
/// VM itself names no host type: every row and native in `quench-runtime` is compiled once,
/// and only these boundary calls go through a pointer.
#[derive(Clone, Copy)]
pub(crate) struct HostStatics {
    pub callback_surface: CallbackSurface,
    pub after_collection: fn(&mut crate::CollectionContext<'_>),
    pub kept_bytes_read: fn(&[u8]),
    pub initialize: fn(&mut crate::NativeContext<'_>) -> Result<(), crate::RootedError>,
    pub resume: fn(&mut crate::NativeContext<'_>) -> Result<(), crate::RootedError>,
    pub initialize_shadow_realm: fn(
        &mut crate::NativeContext<'_>,
        crate::RootId,
    ) -> Result<Option<crate::RootId>, crate::RootedError>,
    pub initialize_promise: fn(
        &mut crate::NativeContext<'_>,
        crate::RootId,
        HostExecutionContext,
    ) -> Result<(), crate::RootedError>,
    pub promise_job_boundary: fn(
        &mut crate::NativeContext<'_>,
        HostExecutionContext,
        bool,
    ) -> Result<(), crate::RootedError>,
    pub promise_settled:
        fn(&mut crate::NativeContext<'_>, HostExecutionContext) -> Result<(), crate::RootedError>,
    pub initialize_import_meta:
        fn(&mut crate::NativeContext<'_>, &str, crate::RootId) -> Result<(), crate::RootedError>,
}

impl HostStatics {
    pub(crate) fn of<T: Host>() -> Self {
        Self {
            callback_surface: T::callback_surface(),
            after_collection: T::after_collection,
            kept_bytes_read: T::kept_bytes_read,
            initialize: T::initialize,
            resume: T::resume,
            initialize_shadow_realm: T::initialize_shadow_realm,
            initialize_promise: T::initialize_promise,
            promise_job_boundary: T::promise_job_boundary,
            promise_settled: T::promise_settled,
            initialize_import_meta: T::initialize_import_meta,
        }
    }

    /// The statics of a runtime only ever restored at rest (`Runtime::new_at_rest`): it never
    /// installs its host, so it links neither installation.
    pub(crate) fn at_rest<T: Host>() -> Self {
        Self {
            initialize: Self::installed,
            resume: T::resume_at_rest,
            ..Self::of::<T>()
        }
    }

    /// A runtime only ever restored from its startup snapshot (`Runtime::new_restored`): the
    /// host resumes as from any startup snapshot but never installs itself.
    pub(crate) fn restored<T: Host>() -> Self {
        Self {
            initialize: Self::installed,
            ..Self::of::<T>()
        }
    }

    fn installed(_: &mut crate::NativeContext<'_>) -> Result<(), crate::RootedError> {
        Err(crate::RootedError::host(
            "a runtime restored at rest does not install its host",
        ))
    }
}

/// Recover a host's own type from the VM's erased host.
#[inline]
pub(crate) fn host_as<T: Host>(host: &mut dyn Host) -> &mut T {
    let any: &mut dyn core::any::Any = host;
    match any.downcast_mut::<T>() {
        Some(host) => host,
        None => panic!("host is not a {}", core::any::type_name::<T>()),
    }
}

#[inline]
pub(crate) fn host_ref_as<T: Host>(host: &dyn Host) -> &T {
    let any: &dyn core::any::Any = host;
    match any.downcast_ref::<T>() {
        Some(host) => host,
        None => panic!("host is not a {}", core::any::type_name::<T>()),
    }
}

/// Borrowed capability context. It exposes typed host effects without
/// handing heap cells or guest `Value` handles to the host.
pub struct HostContext<'a> {
    host: &'a mut dyn Host,
}

impl<'a> HostContext<'a> {
    pub fn new(host: &'a mut dyn Host) -> Self {
        Self { host }
    }

    pub fn invoke(&mut self, capability: CapabilityId, text: Option<&str>) -> f64 {
        match capability {
            CapabilityId::WriteLine => {
                self.host.write_line(text.unwrap_or_default());
                0.0
            }
            CapabilityId::WriteErr => {
                self.host.write_err(text.unwrap_or_default());
                0.0
            }
            CapabilityId::ClockMillis => self.host.clock_millis(),
            CapabilityId::Done => {
                self.host.done(text);
                0.0
            }
            CapabilityId::CreateRealm => 0.0,
            CapabilityId::IsHTMLDDA => 0.0,
        }
    }
}

#[derive(Default)]
pub struct SystemHost;

impl Host for SystemHost {
    fn write_line(&mut self, text: &str) {
        let _ = writeln!(io::stdout().lock(), "{text}");
    }

    fn write_err(&mut self, text: &str) {
        let _ = writeln!(io::stderr().lock(), "{text}");
    }

    fn clock_millis(&mut self) -> f64 {
        crate::clock::unix_millis()
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod image;
pub mod resident_pages;
mod interface;
#[path = "host_module_load.rs"]
mod module_load;
pub use module_load::{ModuleLoadError, ModuleLoadErrorKind};
