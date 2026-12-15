//! The shared run of a linked image: its entry is bound from the image's catalog, its namespace and
//! native resolver are read from that entry, and the host its driver names runs it. A driver
//! constructs its host and calls `run_image`; the process's start and exit stay with the driver.

use crate::{
    BuiltinTable, ExecutionMode, JsError, MemoryPolicy, NativeJsProgram, NativeProgramNamespace,
    NativeSourceError, Runtime, SystemHost,
};

/// How a linked image's run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageExit {
    /// The entry ran to completion.
    Completed,
    /// The entry's top-level await never settled.
    PendingTopLevelAwait,
    /// The guest exited with `code`.
    GuestExit { code: i32 },
}

impl ImageExit {
    /// The process's exit status.
    pub fn exit_status(self) -> u8 {
        match self {
            Self::Completed => 0,
            Self::PendingTopLevelAwait => crate::UNSETTLED_TOP_LEVEL_AWAIT_EXIT,
            Self::GuestExit { code } => u8::try_from(code).unwrap_or(1),
        }
    }

    /// The process's exit status as `std::process::ExitCode`.
    pub fn exit_code(self) -> std::process::ExitCode {
        std::process::ExitCode::from(self.exit_status())
    }
}

/// The host a linked image's entry runs on. Its driver constructs the host; `run_image` binds the
/// entry and hands the host the resolver of the native programs the entry's namespace names.
pub trait ImageHost {
    /// Runs `entry` on this host, its native programs looked up through `resolver`.
    fn execute(
        self,
        entry: &NativeJsProgram,
        resolver: impl Fn(&str, &[&str]) -> Result<Option<NativeJsProgram>, NativeSourceError> + 'static,
    ) -> Result<ImageExit, String>;
}

/// Runs a linked image on `host`: `bind` binds the entry from the image's catalog, and `resolve`
/// looks up a native program by the namespace the entry reads.
pub fn run_image<H: ImageHost>(
    host: H,
    bind: impl FnOnce() -> Result<NativeJsProgram, String>,
    resolve: impl Fn(
        &NativeProgramNamespace,
        &str,
        &[&str],
    ) -> Result<Option<NativeJsProgram>, NativeSourceError>
    + 'static,
) -> Result<ImageExit, String> {
    let entry = bind()?;
    let namespace = NativeProgramNamespace::from_entry(entry.residual())?;
    host.execute(&entry, move |name, parts| resolve(&namespace, name, parts))
}

/// The pure-ECMAScript host: the runtime's own system host, with the image's builtins and no Node
/// host, so the executable links `quench_runtime` alone.
pub struct CoreImage {
    builtins: &'static BuiltinTable,
}

impl CoreImage {
    /// A core host for an image whose builtins are `builtins`.
    pub fn new(builtins: &'static BuiltinTable) -> Self {
        Self { builtins }
    }
}

impl ImageHost for CoreImage {
    fn execute(
        self,
        entry: &NativeJsProgram,
        resolver: impl Fn(&str, &[&str]) -> Result<Option<NativeJsProgram>, NativeSourceError> + 'static,
    ) -> Result<ImageExit, String> {
        let policy = MemoryPolicy::default();
        apply_allocator_policy(policy);
        let mut runtime = Runtime::new_static_with_builtins(SystemHost, self.builtins);
        runtime.set_execution_mode(ExecutionMode::NativeOnly);
        runtime.set_memory_policy(policy);
        runtime.set_native_program_resolver(resolver);
        let program = entry.residual();
        runtime
            .execute_native_deferred_jobs(entry)
            .map_err(|error| uncaught(&error))?;
        runtime
            .run_host_jobs(program)
            .map_err(|error| uncaught(&error))?;
        runtime
            .finish_deferred_execution(program)
            .map_err(|error| uncaught(&error))?;
        let pending = runtime
            .module_evaluation_pending(program)
            .map_err(|error| uncaught(&error))?;
        Ok(match pending {
            true => ImageExit::PendingTopLevelAwait,
            false => ImageExit::Completed,
        })
    }
}

/// Serve small requests from Quench's allocator under the throughput policy, as the Node host's
/// `allocator_policy` does; the memory-first policy keeps the system allocator.
fn apply_allocator_policy(policy: MemoryPolicy) {
    #[cfg(unix)]
    if policy == MemoryPolicy::Throughput {
        quench_alloc::QuenchAlloc::enable();
    }
    #[cfg(not(unix))]
    let _ = policy;
}

/// An uncaught guest exception ends the process with status 1 and the error on stderr, as the
/// Node host's uncaught path does.
fn uncaught(error: &JsError) -> String {
    format!("Uncaught {error}")
}
