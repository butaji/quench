//! The AOT image as the u-jit projection of the closed program (Futamura's first projection, Ershov's
//! mixed computation): every instruction is its staged row on the `Emit` stage (`closed::step`), guided by
//! the facts the one abstract solver proves of the whole program (`staged::abstract_program::solve`). The
//! driver here only names entities: a function's registers as variables in the representation their facts
//! name (`homes`), its blocks, the calls its rows decode, and the edges a value crosses to the support
//! object (`replay_support`). A row that leaves residue, or a fact the solve leaves open, refuses the program
//! with its reason: nothing here lowers an instruction by hand.
//!
//! Owner: the AOT projection driver (TOD-2740).
#[path = "projection/dates.rs"]
mod dates;
#[path = "projection/function.rs"]
mod function;
#[path = "projection/homes.rs"]
mod homes;
#[path = "projection/module.rs"]
mod module;
#[path = "projection/objects.rs"]
mod objects;
#[path = "projection/residual_report.rs"]
mod residual_report;
#[path = "projection/statics.rs"]
mod statics;
#[path = "projection/tier.rs"]
mod tier;

use quench_runtime::vm::tier_policy::JS_COMPILED_MAX_INSTRUCTIONS;
use serde_json::{Value, json};
use std::path::Path;

/// Whether this compiler's support object starts the process itself (`replay_support/bare.rs`), with no C
/// library.
pub(super) const BARE: bool = cfg!(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
));

/// The projection's object of a program, or why it refuses it.
pub(super) type Built = Result<Plan, String>;

pub(super) use tier::Plan;

/// Online projections charge work to startup. Explicit compilation can solve the entire program.
pub(super) enum ProjectionScope {
    Online,
    Offline,
}

/// The object of the script `entry` lowered for `target`.
pub(super) fn program_object(
    entry: &Path,
    target: &quench_runtime::vm::native_code::NativeTarget,
    scope: ProjectionScope,
) -> Built {
    if !BARE {
        return Err("no bare support object on this target".into());
    }
    let program = specialized(entry)?;
    if matches!(scope, ProjectionScope::Online)
        && (0..program.function_count())
            .flat_map(|index| program.function(index).instructions())
            .nth(JS_COMPILED_MAX_INSTRUCTIONS)
            .is_some()
    {
        return Err("program exceeds the online projection budget".into());
    }
    let contract = tier::contract(&program)?;
    let path = entry.canonicalize().unwrap_or_else(|_| entry.to_path_buf());
    let regions = tier::regions(&program);
    let mut aot = tier::Aot { program: &program, target, path: path.display().to_string() };
    quench_rows::lifecycle::specialize(&regions, &contract, &mut aot).map_err(|decline| match decline {
        quench_rows::lifecycle::Decline::Refused(reason) => reason,
        quench_rows::lifecycle::Decline::NothingToSpecialize => "no fact to specialize on".to_owned(),
    })
}

/// Links the projection's object `built` to an image at `output`: whether it did; `report` names why not.
pub(super) fn compile(
    built: Built,
    output: &Path,
    work: &Path,
    report: &mut Value,
) -> Result<bool, String> {
    match built {
        Ok(object) => {
            super::image_link::link_object(&object, output, work)?;
            report["residual"] = json!({"status": "image", "compiled": residual_report::of(object.residual())});
            report["engine_linked"] = json!(false);
            Ok(true)
        }
        Err(reason) => {
            report["residual"] = json!({"status": "engine", "reason": reason});
            Ok(false)
        }
    }
}

/// Runs the script `entry` with `arguments` (`process.argv.slice(2)`) as its image: the process becomes the image
/// (`exec`), so this returns only where the projection refuses the script (`None`: the engine runs it) or the image
/// cannot start. The projection runs once per script and compiler (`Cached`): a later run execs the cached image, or
/// goes straight to the engine where the projection refused, so no run after the first pays the solve.
pub(crate) fn run(entry: &Path, arguments: &[String]) -> Option<i32> {
    use std::os::unix::process::CommandExt;
    // Skip the speculative parse and worker when the frontend already expects an oversized program.
    let bytes = entry.metadata().ok()?.len();
    if quench_runtime::compile::estimated_instructions(bytes) > JS_COMPILED_MAX_INSTRUCTIONS as u64 {
        return None;
    }
    let image = Cached::of(entry)?.resolve(entry)?;
    if quench_runtime::trace::Channel::JsJit.on() {
        // The differential's engagement line: this run is the image's, not an engine's.
        eprintln!("QUENCH_TIER_EVENTS {{\"residual\":1}}");
    }
    let failed = std::process::Command::new(&image).args(arguments).exec();
    eprintln!("quench: the image {} could not start: {failed}", image.display());
    None
}

/// Where a script's projection is cached: keyed by the script's path and bytes and by this compiler's own build
/// (its executable's length and modification time), its image, or the reason the projection refused it.
struct Cached {
    directory: std::path::PathBuf,
    image: std::path::PathBuf,
    refused: std::path::PathBuf,
}

impl Cached {
    fn of(entry: &Path) -> Option<Self> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        entry.canonicalize().ok()?.hash(&mut hasher);
        std::fs::read(entry).ok()?.hash(&mut hasher);
        let compiler = std::fs::metadata(std::env::current_exe().ok()?).ok()?;
        (compiler.len(), compiler.modified().ok()).hash(&mut hasher);
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".cache")))
            .unwrap_or_else(std::env::temp_dir);
        let directory = base.join("quench").join("images");
        let key = format!("{:016x}", hasher.finish());
        Some(Self {
            image: directory.join(&key),
            refused: directory.join(format!("{key}.refused")),
            directory,
        })
    }

    /// Only a miss needs a worker. Remember a refusal even on the first run in an empty cache.
    fn resolve(self, entry: &Path) -> Option<std::path::PathBuf> {
        if self.refused.is_file() {
            return None;
        }
        if self.image.is_file() {
            return Some(self.image);
        }
        let target = quench_runtime::vm::native_code::NativeTarget::host();
        let owned = entry.to_path_buf();
        let built = std::thread::Builder::new()
            .name("quench-residual".into())
            .stack_size(quench_runtime::WORKER_STACK_SIZE)
            .spawn(move || program_object(&owned, &target, ProjectionScope::Online))
            .ok()?
            .join()
            .ok()?;
        match built {
            Ok(plan) => {
                self.link(&plan).ok()?;
                Some(self.image)
            }
            Err(reason) => {
                std::fs::create_dir_all(&self.directory).ok()?;
                let _ = std::fs::write(&self.refused, reason);
                None
            }
        }
    }

    /// Links `object` to the cached image.
    fn link(&self, object: &Plan) -> Result<(), String> {
        let work = self.directory.join(format!("work-{}", std::process::id()));
        std::fs::create_dir_all(&work).map_err(|error| error.to_string())?;
        let staged = work.join("image");
        let linked = super::image_link::link_object(object, &staged, &work)
            .and_then(|()| std::fs::rename(&staged, &self.image).map_err(|error| error.to_string()));
        let _ = std::fs::remove_dir_all(&work);
        linked
    }
}

/// The dynamic code one of `files` runs (`ResidualProgram::dynamic_code`), with the file that runs it.
pub(super) fn dynamic_code<'p>(files: impl IntoIterator<Item = &'p Path>) -> Option<String> {
    files.into_iter().find_map(|file| {
        let construct = specialized(file).ok()?.dynamic_code()?;
        Some(format!("{construct} in {}", file.display()))
    })
}

/// The program of the script `entry`: a Lua chunk as its front-end compiles it, an ES module as one, any
/// other wrapped as a CommonJS module is, as TypeScript where its extension names it.
fn specialized(entry: &Path) -> Result<quench_runtime::ResidualProgram, String> {
    use quench_runtime::Engine;
    let source =
        std::fs::read_to_string(entry).map_err(|error| format!("{}: {error}", entry.display()))?;
    let name = entry.display().to_string();
    if entry.extension() == Some(quench_lua::SOURCE_EXTENSION.as_ref()) {
        let chunk = quench_lua::file_chunk_name(&name);
        return quench_lua::compiler::compile_chunk(source.as_bytes(), &chunk);
    }
    let module =
        crate::host::shared_vm::commonjs::source_kind(entry)? == quench_runtime::SourceKind::Module;
    let typescript = entry
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(crate::host::shared_vm::typescript_files::TypeScriptFile::of_extension)
        .is_some();
    let wrapped = || {
        [
            crate::host::shared_vm::commonjs::WRAPPER_PREFIX,
            source.as_str(),
            crate::host::shared_vm::commonjs::WRAPPER_SUFFIX,
        ]
        .concat()
    };
    let specialized = match (module, typescript) {
        (true, true) => Engine::specialize_typescript_module(&source, &name),
        (true, false) => Engine::specialize_module(&source, &name),
        (false, true) => Engine::specialize_typescript(&wrapped(), &name),
        (false, false) => Engine::specialize(&wrapped(), &name),
    };
    specialized.map_err(|diagnostics| {
        diagnostics
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })
}
