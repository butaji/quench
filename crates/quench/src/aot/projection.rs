//! The AOT image as the u-jit projection of the closed program (Futamura's first projection, Ershov's
//! mixed computation): every instruction is its staged row on the `Emit` stage (`closed::step`), guided by
//! the facts the one abstract solver proves of the whole program (`staged::abstract_program::project`). The
//! driver here only names entities: a function's registers as variables in the representation their facts
//! name (`homes`), its blocks, the calls its rows decode, and the edges a value crosses to the support
//! object (`replay_support`). A row that leaves residue, or a fact the solve leaves open, refuses the program
//! with its reason: nothing here lowers an instruction by hand.
//!
//! Owner: the AOT projection driver (TOD-2740).
#[path = "projection/function.rs"]
mod function;
#[path = "projection/homes.rs"]
mod homes;
#[path = "projection/module.rs"]
mod module;
#[path = "projection/refusal.rs"]
mod refusal;
#[path = "projection/tier.rs"]
mod tier;

use quench_runtime::vm::tier_policy::JS_COMPILED_MAX_INSTRUCTIONS;
use std::path::Path;
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::lifetime::PlacementColumns;
use refusal::{ProgramRefusal, Rule, closed};

/// Select the embedding with the front end, before path canonicalization.
/// Inspecting source for dynamic code never needs to instantiate a realm.
type Realm = fn(&str) -> Abstract;

fn node_realm(_: &str) -> Abstract {
    let mut stage = Abstract::default();
    let host = crate::host::NodeHost::with_capabilities(Vec::new(), crate::host::HostCapabilities::all());
    stage.close_host(quench_runtime::Runtime::new(host).global_names());
    stage
}

fn lua_realm(path: &str) -> Abstract {
    let host = quench_lua::stdlib::LuaHost::new(path, Vec::new());
    Abstract::bare_host(&host, quench_lua::compiler::GLOBAL_ENV_NAME)
}

/// Whether this compiler's support object starts the process itself (`replay_support/bare.rs`), with no C
/// library.
pub(super) const BARE: bool = cfg!(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
));

/// The projection's object of a program, or why it refuses it.
pub(super) type Built = Result<Plan, ProgramRefusal>;

pub(super) use tier::Plan;

/// The projection's outcome with the solve's placements, which a refusal keeps when the solve completed over a closed
/// program (`refusal::closed`): the engine installs them with or without an image.
pub(super) struct Projected {
    pub(super) built: Built,
    pub(super) facts: Option<PlacementColumns>,
}

/// Online projections charge work to startup. Explicit compilation can solve the entire program.
pub(super) enum ProjectionScope {
    Online,
    Offline,
}

/// The object of the script `entry` lowered for `target`; `facts` receives the solve's placements once it has run.
fn program_object(
    entry: &Path,
    target: &quench_runtime::vm::native_code::NativeTarget,
    scope: ProjectionScope,
    facts: &mut Option<PlacementColumns>,
) -> Built {
    if !BARE {
        return Err(ProgramRefusal::Program(Rule::NoBareSupport));
    }
    let (program, realm) = specialized(entry)?;
    if matches!(scope, ProjectionScope::Online)
        && (0..program.function_count())
            .flat_map(|index| program.function(index).instructions())
            .nth(JS_COMPILED_MAX_INSTRUCTIONS)
            .is_some()
    {
        return Err(Rule::OverOnlineBudget.into());
    }
    let contract = tier::contract(&program)?;
    let path = entry.canonicalize().unwrap_or_else(|_| entry.to_path_buf());
    let mut aot = tier::Aot { realm, target, path: path.display().to_string(), facts };
    quench_rows::lifecycle::specialize(&program, &contract, &mut aot).map_err(|decline| match decline {
        quench_rows::lifecycle::Decline::Refused(refusal) => refusal,
        quench_rows::lifecycle::Decline::NothingToSpecialize => {
            ProgramRefusal::Program(Rule::NoFactToSpecialize)
        }
    })
}

/// Project on the compiler stack for both compilation and cached execution.
pub(super) fn project(
    entry: &Path,
    target: &quench_runtime::vm::native_code::NativeTarget,
    scope: ProjectionScope,
) -> Result<std::thread::JoinHandle<Projected>, String> {
    let (entry, target) = (entry.to_path_buf(), target.clone());
    std::thread::Builder::new()
        .name("quench-residual".into())
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(move || {
            let mut facts = None;
            let built = program_object(&entry, &target, scope, &mut facts);
            Projected { built, facts }
        })
        .map_err(|error| error.to_string())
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
    let cached = Cached::of(entry)?;
    let image = cached.resolve(entry)?;
    if quench_runtime::trace::Channel::Jones.on() {
        if let Ok(census) = std::fs::read_to_string(&cached.census) {
            eprint!("{census}");
        }
    }
    if quench_runtime::trace::Channel::JsJit.on() {
        // The differential's engagement line: this run is the image's, not an engine's.
        eprintln!("QUENCH_TIER_EVENTS {{\"residual\":1}}");
    }
    let failed = std::process::Command::new(image).args(arguments).exec();
    eprintln!("quench: the image {} could not start: {failed}", image.display());
    None
}

/// The solve's placements a script's projection leaves, read back by the engine (`placements`).
pub(crate) fn placements(entry: &Path) -> Option<PlacementColumns> {
    let cached = Cached::of(entry)?;
    PlacementColumns::decode(&std::fs::read(&cached.facts).ok()?)
}

/// Where a script's projection is cached: keyed by the script's path and bytes and by this compiler's own build
/// (its executable's length and modification time, and the runtime's ABI), its image, or the reason the projection
/// refused it, and the solve's placements (`facts`).
struct Cached {
    directory: std::path::PathBuf,
    image: std::path::PathBuf,
    refused: std::path::PathBuf,
    /// The image's Jones residual census (`residual_report::census`), read back each run under the `jones` trace.
    census: std::path::PathBuf,
    /// The solve's placements (`PlacementColumns::encode`), read by an engine run of the script with no image.
    facts: std::path::PathBuf,
}

impl Cached {
    fn of(entry: &Path) -> Option<Self> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        entry.canonicalize().ok()?.hash(&mut hasher);
        std::fs::read(entry).ok()?.hash(&mut hasher);
        let compiler = std::fs::metadata(std::env::current_exe().ok()?).ok()?;
        (compiler.len(), compiler.modified().ok()).hash(&mut hasher);
        quench_runtime::ResidualProgram::RUNTIME_ABI_FINGERPRINT.hash(&mut hasher);
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".cache")))
            .unwrap_or_else(std::env::temp_dir);
        let directory = base.join("quench").join("images");
        let key = format!("{:016x}", hasher.finish());
        Some(Self {
            image: directory.join(&key),
            refused: directory.join(format!("{key}.refused")),
            census: directory.join(format!("{key}.census")),
            facts: directory.join(format!("{key}.facts")),
            directory,
        })
    }

    /// Only a miss needs a worker. Remember a refusal even on the first run in an empty cache.
    fn resolve(&self, entry: &Path) -> Option<&Path> {
        if self.refused.is_file() {
            return None;
        }
        if self.image.is_file() {
            return Some(&self.image);
        }
        let target = quench_runtime::vm::native_code::NativeTarget::host();
        let projected = project(entry, &target, ProjectionScope::Online).ok()?.join().ok()?;
        std::fs::create_dir_all(&self.directory).ok()?;
        match projected.built {
            Ok(plan) => {
                self.store_facts(projected.facts.as_ref());
                self.link(&plan).ok()?;
                Some(&self.image)
            }
            Err(reason) => {
                let _ = std::fs::write(&self.refused, reason.to_string());
                if closed(&reason) {
                    self.store_facts(projected.facts.as_ref());
                }
                None
            }
        }
    }

    /// Writes the solve's placements to `facts`, if the solve ran: through a temporary file, so an engine
    /// that reads them mid-write sees the old file or none.
    fn store_facts(&self, placements: Option<&PlacementColumns>) {
        let Some(columns) = placements else {
            return;
        };
        let temporary = self.directory.join(format!("facts-{}", std::process::id()));
        if std::fs::write(&temporary, columns.encode()).is_ok() {
            let _ = std::fs::rename(&temporary, &self.facts);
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
        linked.and_then(|()| {
            std::fs::write(&self.census, super::jones::residual_report::census(object.residual().as_ref())).map_err(|error| error.to_string())
        })
    }
}

/// The dynamic code one of `files` runs (`ResidualProgram::dynamic_code`), with the file that runs it.
pub(super) fn dynamic_code<'p>(files: impl IntoIterator<Item = &'p Path>) -> Option<String> {
    files.into_iter().find_map(|file| {
        let construct = specialized(file).ok()?.0.dynamic_code()?;
        Some(format!("{construct} in {}", file.display()))
    })
}

/// The program of the script `entry`: a Lua chunk as its front-end compiles it, an ES module as one, any
/// other wrapped as a CommonJS module is, as TypeScript where its extension names it.
fn specialized(entry: &Path) -> Result<(quench_runtime::ResidualProgram, Realm), Rule> {
    let source = std::fs::read_to_string(entry)
        .map_err(|error| Rule::Frontend(format!("{}: {error}", entry.display())))?;
    let name = entry.display().to_string();
    if entry.extension() == Some(quench_lua::SOURCE_EXTENSION.as_ref()) {
        let chunk = quench_lua::file_chunk_name(&name);
        let program = quench_lua::compiler::compile_chunk(source.as_bytes(), &chunk).map_err(Rule::Frontend)?;
        return Ok((program, lua_realm));
    }
    script(entry, &source, &name).map(|program| (program, node_realm as Realm))
}

fn script(entry: &Path, source: &str, name: &str) -> Result<quench_runtime::ResidualProgram, Rule> {
    use quench_runtime::Engine;
    let module =
        crate::host::shared_vm::commonjs::source_kind(entry).map_err(Rule::Frontend)? == quench_runtime::SourceKind::Module;
    let typescript = entry
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(crate::host::shared_vm::typescript_files::TypeScriptFile::of_extension)
        .is_some();
    let wrapped = || {
        [
            crate::host::shared_vm::commonjs::WRAPPER_PREFIX,
            source,
            crate::host::shared_vm::commonjs::WRAPPER_SUFFIX,
        ]
        .concat()
    };
    let specialized = match (module, typescript) {
        (true, true) => Engine::specialize_typescript_module(source, name),
        (true, false) => Engine::specialize_module(source, name),
        (false, true) => Engine::specialize_typescript(&wrapped(), name),
        (false, false) => Engine::specialize(&wrapped(), name),
    };
    specialized.map_err(|diagnostics| {
        Rule::Frontend(diagnostics.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))
    })
}
