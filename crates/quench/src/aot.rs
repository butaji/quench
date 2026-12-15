//! Linked native execution and build-time Node source inputs.

use crate::NodeHost;
use quench_runtime::{NativeImageSupport, Runtime};

pub const BOOTSTRAP_ABI: u64 = crate::host::shared_vm::BOOTSTRAP_ABI;

mod assets;
pub(crate) use assets::ModuleAssetState;
pub use assets::{
    EmbeddedImportResolution, EmbeddedModuleFile, EmbeddedModuleResolution, EmbeddedModuleSource,
    EmbeddedModules, EmbeddedSourceView, ModuleAssets, ModuleFile, PreparedModuleSource,
};
mod graph;
mod host_operations;
pub(crate) mod image;
pub use graph::{DependencyGraph, GraphRequirement};
mod builtin_families;
mod closed_world;
mod compiler;
mod image_link;
mod jones;
mod projection;
pub(crate) use projection::run as run_image;
mod variant;
pub use compiler::{
    CompiledSource, CompiledSources, DeferredSourceSyntaxError, ImageHost, SourceManifest,
};
pub use quench_runtime::native_link::NativeImageInputs;

/// One compiler-owned source pool, shared by all embedding hosts.
#[macro_export]
macro_rules! linked_source_pool {
    ($($tokens:tt)*) => { quench_runtime::linked_source_pool! { $($tokens)* } };
}

/// Node's host selection for the shared linked-program catalog: the catalog's programs are the
/// erased host's (`ErasedHost`), which the driver wraps its `NodeHost` in.
#[macro_export]
macro_rules! linked_native_sources {
    ($($tokens:tt)*) => { quench_runtime::linked_native_sources! { host quench_runtime::ErasedHost; $($tokens)* } };
}

/// Derive a static loader archive from compiler-owned raw inputs and edges.
#[macro_export]
macro_rules! linked_module_assets {
    ($factory:ident; entry $entry:expr; files {
        $($path:literal => ($bytes:literal, $kind:ident, $prepared:expr),)*
    } resolutions {
        $(($parent:literal, $specifier:literal) => $target:literal,)*
    } views {
        $(($view_path:literal, $view_key:literal) => $view_source:literal,)*
    }) => {
        $crate::linked_module_assets! {
            values $factory; entry $entry; files {
                $($path => (bytes include_bytes!($bytes), $kind, $prepared),)*
            } resolutions {
                $(($parent, $specifier) => $target,)*
            } views {
                $(($view_path, $view_key) => source include_str!($view_source),)*
            }
        }
    };
    (values $factory:ident; entry $entry:expr; files {
        $($path:literal => (bytes $bytes:expr, $kind:ident, $prepared:expr),)*
    } resolutions {
        $(($parent:literal, $specifier:literal) => $target:literal,)*
    } views {
        $(($view_path:literal, $view_key:literal) => source $view_source:expr,)*
    } $(imports {
        $(($import_referrer:literal, $import_specifier:literal) => $import_target:literal,)*
    } modules {
        $($module_name:literal => source $module_source:expr, $(typescript $module_typescript:expr,)?)*
    })?) => {
        pub fn $factory() -> &'static $crate::aot::EmbeddedModules {
            static MODULES: $crate::aot::EmbeddedModules = $crate::aot::EmbeddedModules {
                entry: $entry,
                files: &[$($crate::aot::EmbeddedModuleFile {
                    path: $path, bytes: $bytes, kind: quench_runtime::SourceKind::$kind, prepared: $prepared,
                },)*],
                resolutions: &[$($crate::aot::EmbeddedModuleResolution { parent: $parent, specifier: $specifier, target: $target },)*],
                views: &[$($crate::aot::EmbeddedSourceView { path: $view_path, key: $view_key, source: $view_source },)*],
                imports: &[$($($crate::aot::EmbeddedImportResolution { referrer: $import_referrer, specifier: $import_specifier, target: $import_target },)*)?],
                modules: &[$($($crate::aot::EmbeddedModuleSource { name: $module_name, source: $module_source, typescript: false $(|| $module_typescript)? },)*)?],
            };
            &MODULES
        }
    };
}

/// Execute linked code with the same Node jobs, exit status and errors as the CLI.
pub fn execute_native(
    host: NodeHost,
    program: &quench_runtime::NativeJsProgram,
) -> Result<crate::shared_run::ImageExit, String> {
    execute_native_with_teardown(
        host,
        program,
        crate::shared_run::Teardown::Free,
        NativeImageSupport::Static,
        None,
    )
}

/// The Node host a linked image's entry runs on: the arguments and embedded modules its driver
/// reads, its capabilities, and the support, optional layers and startup snapshot its driver selects.
pub struct NodeImage {
    argv: Vec<String>,
    assets: &'static EmbeddedModules,
    capabilities: crate::host::HostCapabilities,
    support: NativeImageSupport,
    reaches_intl: bool,
    runs_wasm: bool,
    bootstrap: Option<&'static [u8]>,
}

impl NodeImage {
    /// The image's host: `argv` and `assets` as its process has them, `capabilities` as its
    /// program reaches them, and the layer flags its build recorded.
    pub fn new(
        argv: Vec<String>,
        assets: &'static EmbeddedModules,
        capabilities: crate::host::HostCapabilities,
        support: NativeImageSupport,
        reaches_intl: bool,
        runs_wasm: bool,
        bootstrap: Option<&'static [u8]>,
    ) -> Self {
        Self {
            argv,
            assets,
            capabilities,
            support,
            reaches_intl,
            runs_wasm,
            bootstrap,
        }
    }
}

impl quench_runtime::native_link::ImageHost for NodeImage {
    fn execute(
        self,
        entry: &quench_runtime::NativeJsProgram,
        resolver: impl Fn(
            &str,
            &[&str],
        ) -> Result<
            Option<quench_runtime::NativeJsProgram>,
            quench_runtime::NativeSourceError,
        > + 'static,
    ) -> Result<crate::shared_run::ImageExit, String> {
        let host = NodeHost::with_capabilities(self.argv, self.capabilities)
            .with_exec_argv(Vec::new())?
            .with_embedded_modules(self.assets)
            .with_native_programs(resolver);
        enable_optional_layers(self.support, self.reaches_intl, self.runs_wasm);
        execute_native_with_teardown(
            host,
            entry,
            crate::shared_run::Teardown::ProcessExit,
            self.support,
            self.bootstrap,
        )
    }
}

/// Installs the optional layers an image links, each only where its program can reach it: the
/// source frontend, wherever the support allows dynamic source, so the program may compile what it
/// loads; the Intl and Temporal layer; the WebAssembly frontend.
fn enable_optional_layers(support: NativeImageSupport, reaches_intl: bool, runs_wasm: bool) {
    if support.allows_dynamic_source() {
        crate::host::enable_dynamic_source();
    }
    if reaches_intl {
        quench_runtime::install_intl();
    }
    if runs_wasm {
        crate::host::enable_wasm();
    }
}

/// Runs an image's process, which its driver's C `main` calls in place of std's runtime start,
/// and exits with its status. Of what std's start does, the process keeps what it relies on:
/// standard descriptors that are open (a closed one is `/dev/null`, so no file the program
/// opens takes its number) and SIGPIPE ignored, so a write to a closed pipe is an `EPIPE`
/// error as in Node. It leaves out the main thread's stack-overflow handler, whose setup reads
/// the process's whole memory map; the program runs on a thread of its own
/// (`shared_run::run_node_worker`). The exit flushes std's buffered output as std's does.
pub fn run_image_process(run: impl FnOnce() -> Result<u8, String> + Send + 'static) -> ! {
    open_closed_standard_descriptors();
    // SAFETY: a plain system call, before any thread starts.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
    let status = match crate::host::process_start::begin_main()
        .and_then(|()| crate::shared_run::run_node_worker(run))
    {
        Ok(status) => status,
        Err(error) => {
            eprintln!("quench: {error}");
            1
        }
    };
    std::process::exit(i32::from(status))
}

/// Opens `/dev/null` on each standard descriptor that is closed, so no file the program opens
/// takes its number.
fn open_closed_standard_descriptors() {
    // SAFETY: plain system calls on the standard descriptors, before any thread starts.
    unsafe {
        let mut descriptors =
            [libc::STDIN_FILENO, libc::STDOUT_FILENO, libc::STDERR_FILENO].map(|fd| libc::pollfd {
                fd,
                events: 0,
                revents: 0,
            });
        if libc::poll(
            descriptors.as_mut_ptr(),
            descriptors.len() as libc::nfds_t,
            0,
        ) >= 0
        {
            for descriptor in descriptors {
                if descriptor.revents & libc::POLLNVAL != 0 {
                    libc::open(c"/dev/null".as_ptr(), libc::O_RDWR);
                }
            }
        }
    }
}

fn execute_native_with_teardown(
    host: NodeHost,
    program: &quench_runtime::NativeJsProgram,
    teardown: crate::shared_run::Teardown,
    support: NativeImageSupport,
    bootstrap: Option<&'static [u8]>,
) -> Result<crate::shared_run::ImageExit, String> {
    let bootstrap = bootstrap.filter(|_| host.accepts_native_bootstrap());
    let mut runtime = crate::shared_run::EntryRuntime::new(
        Runtime::new(host),
        support.execution_mode(),
        crate::shared_run::select_memory_policy(),
        teardown,
    );
    let execution = match bootstrap {
        Some(bytes) => runtime.execute_native_from_snapshot(
            std::rc::Rc::new(bytes),
            program,
            |host, reader| host.read_snapshot(reader),
        ),
        None => runtime.execute_native_deferred_jobs(program),
    };
    finish_native(runtime, program, execution)
}

/// The completion of a native entry's run, or why the image failed it.
fn finish_native(
    mut runtime: crate::shared_run::EntryRuntime,
    program: &quench_runtime::NativeJsProgram,
    execution: Result<(), quench_runtime::JsError>,
) -> Result<crate::shared_run::ImageExit, String> {
    let completion =
        crate::shared_run::finish_shared_execution(&mut runtime, program.residual(), execution)?;
    let rejected = runtime.native_execution_rejections();
    if rejected != 0 {
        return Err(format!(
            "native AOT execution rejected {rejected} unsupported operation(s)"
        ));
    }
    if let Some(path) = runtime.host_mut().missing_frozen_source() {
        return Err(format!(
            "native AOT image omitted required module source: {}",
            path.display()
        ));
    }
    Ok(completion)
}

/// The lane helper symbols an ahead image's objects name (`quench_lane_helper_<Name>`), defined
/// here once for the Node host: an image's driver links them from this library instead of
/// instantiating every helper, and all they reach, in its own crate (about 2 minutes per row).
#[cfg(feature = "native-execution")]
#[unsafe(export_name = "quench_lane_helper_symbols")]
pub extern "C" fn export_lane_helper_symbols() {
    quench_runtime::define_lane_helper_symbols()
}

mod link;
pub use link::{NativeLinkAudit, NativeSupport};
pub use quench_runtime::native_link::{DynamicInterface, ExportPolicy};
pub mod cli;
