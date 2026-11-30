//! The mini host's image driver: the program and its named builtin modules compile ahead to
//! native code, and execute on the runtime's own realm with a host whose whole Node surface is
//! `process` (argv, stdin chunks, stdout writes, exit) written to the process's descriptors.
//! It links no Node host library, no bootstrap snapshot and no operation table.

use quench_runtime::{
    ExecutionMode, Host, HostFunction, HostFunctionId, ModuleLoadError, ModuleSource,
    NativeContext, NativeProgramNamespace, NativeSourceKey, RootId, RootedError, Runtime,
};

/// Every runtime layer (engine, intl, stencils) links through this facade: the core calls their
/// `extern "Rust"` symbols, so a binary that uses the core must name the crate.
extern crate quench_layers;

/// The runtime's size-classed small-object allocator (`quench_alloc`), which the Node driver
/// also installs (`quench::GLOBAL_ALLOCATOR`).
#[cfg(unix)]
#[global_allocator]
static GLOBAL_ALLOCATOR: quench_alloc::QuenchAlloc = quench_alloc::QuenchAlloc::new();

include!(env!("QUENCH_NATIVE_CATALOG"));

/// One read from the input descriptor asks for at most this many bytes.
const INPUT_CHUNK_BYTES: usize = 65_536;

/// The mini host: the process inputs a program's `process` global reads, and the compiled
/// module texts its imports resolve against.
pub struct MiniHost {
    argv: Vec<String>,
    /// Input bytes read but not yet decoded: an incomplete UTF-8 sequence waiting for its rest.
    pending: Vec<u8>,
    eof: bool,
}

impl MiniHost {
    fn new() -> Self {
        let mut argv: Vec<String> = std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()).collect();
        argv.insert(1, MINI_APP_PATH.to_owned());
        Self { argv, pending: Vec::new(), eof: false }
    }

    /// The next chunk of the input descriptor, decoded to text; `None` once it ends.
    fn take_chunk(&mut self) -> Option<String> {
        if self.eof {
            return None;
        }
        use std::io::Read;
        let mut bytes = [0u8; INPUT_CHUNK_BYTES];
        let count = std::io::stdin().lock().read(&mut bytes).unwrap_or(0);
        if count == 0 {
            self.eof = true;
            return self.decode_at_end();
        }
        self.pending.extend_from_slice(&bytes[..count]);
        Some(self.decode())
    }

    /// The pending bytes as text, keeping an incomplete final UTF-8 sequence for the next read.
    fn decode(&mut self) -> String {
        let pending = std::mem::take(&mut self.pending);
        match std::str::from_utf8(&pending) {
            Ok(text) => text.to_owned(),
            Err(error) if error.error_len().is_none() => {
                let valid = error.valid_up_to();
                self.pending = pending[valid..].to_vec();
                String::from_utf8_lossy(&pending[..valid]).into_owned()
            }
            Err(_) => String::from_utf8_lossy(&pending).into_owned(),
        }
    }

    fn decode_at_end(&mut self) -> Option<String> {
        let pending = std::mem::take(&mut self.pending);
        let text = String::from_utf8_lossy(&pending).into_owned();
        (!text.is_empty()).then_some(text)
    }
}

/// The host operations `process` exposes, by their index in `FUNCTIONS`.
const READ_OPERATION: HostFunctionId = HostFunctionId(0);
const WRITE_OPERATION: HostFunctionId = HostFunctionId(1);
const EXIT_OPERATION: HostFunctionId = HostFunctionId(2);

const FUNCTIONS: &[HostFunction] = quench_runtime::host_functions![
    method "read" (0) => read,
    method "write" (1) => write,
    method "exit" (1) => exit,
];

fn read(context: &mut NativeContext<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let chunk = context.host_as::<MiniHost>().take_chunk();
    Ok(match chunk {
        Some(text) => context.string_rooted(&text),
        None => context.null(),
    })
}

fn write(context: &mut NativeContext<'_>, _: RootId, arguments: &[RootId]) -> Result<RootId, RootedError> {
    if let Some(value) = arguments.first() {
        use std::io::Write;
        let text = context.to_string(*value)?;
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(text.as_bytes());
        let _ = out.flush();
    }
    Ok(context.boolean(true))
}

fn exit(context: &mut NativeContext<'_>, _: RootId, arguments: &[RootId]) -> Result<RootId, RootedError> {
    let code = match arguments.first() {
        Some(value) => context.to_number(*value)?,
        None => 0.0,
    };
    use std::io::Write;
    let _ = std::io::stdout().flush();
    std::process::exit(code as i32)
}

impl Host for MiniHost {
    fn functions(&self) -> &'static [HostFunction] {
        FUNCTIONS
    }

    fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        let global = context.global_root()?;
        let read = context.host_function_named(READ_OPERATION, "read")?;
        let write = context.host_function_named(WRITE_OPERATION, "write")?;
        let exit = context.host_function_named(EXIT_OPERATION, "exit")?;
        let stdin = context.object_rooted()?;
        context.assign_named_property_rooted(stdin, "read", read)?;
        let stdout = context.object_rooted()?;
        context.assign_named_property_rooted(stdout, "write", write)?;
        let argv = context.host_as::<MiniHost>().argv.clone();
        let arguments: Vec<RootId> = argv.iter().map(|argument| context.string_rooted(argument)).collect();
        let process = context.object_rooted()?;
        let array = context.array_rooted(&arguments)?;
        context.assign_named_property_rooted(process, "argv", array)?;
        context.assign_named_property_rooted(process, "stdin", stdin)?;
        context.assign_named_property_rooted(process, "stdout", stdout)?;
        context.assign_named_property_rooted(process, "exit", exit)?;
        context.assign_named_property_rooted(global, "process", process)
    }

    fn resolve_dynamic_import(&mut self, referrer: &str, specifier: &str) -> Result<Option<ModuleSource>, ModuleLoadError> {
        Ok(LINKED_MODULE_TEXTS.resolve(referrer, specifier))
    }

    fn has_module_source(&self, module: &ModuleSource) -> bool {
        LINKED_MODULE_TEXTS.module(&module.name).is_some()
    }

    fn write_line(&mut self, text: &str) {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(text.as_bytes());
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    }

    fn clock_millis(&mut self) -> f64 {
        const MILLIS_PER_SECOND: f64 = 1000.0;
        let elapsed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        elapsed.map_or(0.0, |elapsed| elapsed.as_secs_f64() * MILLIS_PER_SECOND)
    }
}

/// The image's unit for `key` (`resolve` answers only its own catalog's keys).
///
/// # Safety
/// `namespace` and the catalog belong to the same compiler-owned image.
unsafe fn unit(namespace: &NativeProgramNamespace, key: &NativeSourceKey) -> Result<Option<quench_runtime::NativeJsProgram>, String> {
    let parts = key.parts().collect::<Vec<_>>();
    // SAFETY: the caller's contract.
    unsafe { resolve(namespace, key.name(), &parts) }.map_err(|error| error.to_string())
}

fn run() -> Result<u8, String> {
    // SAFETY: the compiler emits the catalog, metadata and objects together.
    let entry = unsafe { bind_entry() }?;
    let namespace = NativeProgramNamespace::from_entry(entry.residual())?;
    // SAFETY: the catalog and this namespace are one compiler-owned image.
    let stdio = unsafe { unit(&namespace, &NativeSourceKey::global_script(true, MINI_STDIO_SOURCE)) }?;
    let mut modules = Vec::new();
    for &(name, source, _) in LINKED_MODULE_TEXTS.modules {
        let key = NativeSourceKey::new(name, &["specialized", quench_runtime::STATIC_MODULE_GOAL, source])
            .map_err(|error| format!("{name}: {error}"))?;
        // SAFETY: as above.
        if let Some(module) = unsafe { unit(&namespace, &key) }? {
            modules.push(module);
        }
    }
    let mut runtime = Runtime::new_static_with_builtins(MiniHost::new(), &BUILTINS);
    runtime.set_execution_mode(ExecutionMode::NativeOnly);
    runtime.set_native_program_resolver(move |name, parts| {
        // SAFETY: this resolver belongs to the same compiler-owned image.
        unsafe { resolve(&namespace, name, parts) }
    });
    let program = entry.residual();
    let scripts = stdio.into_iter().collect::<Vec<_>>();
    match runtime.execute_native_module_graph(&scripts, &modules, &entry) {
        Ok(()) => {
            runtime.run_host_jobs(program).map_err(|error| uncaught(&error))?;
            runtime.finish_deferred_execution(program).map_err(|error| uncaught(&error))?;
        },
        Err(error) => return Err(uncaught(&error)),
    }
    if runtime.module_evaluation_pending(program).map_err(|error| uncaught(&error))? {
        return Ok(quench_runtime::UNSETTLED_TOP_LEVEL_AWAIT_EXIT);
    }
    Ok(0)
}

/// An uncaught guest exception ends the process with status 1 and the error on stderr, as the
/// Node host's uncaught path does.
fn uncaught(error: &quench_runtime::JsError) -> String {
    format!("Uncaught {error}")
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(code) => std::process::ExitCode::from(code),
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
