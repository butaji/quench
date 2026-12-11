//! Lua 5.1 frontend: lex, parse and resolve Lua source, then lower it onto the engine's
//! JavaScript goal (`emit`), where every Quench tier runs it. The Lua base library travels
//! with the program (`prelude*.js`, in `PRELUDE` order).

mod ast;
mod bitset;
#[cfg(feature = "runtime")]
mod direct;
mod emit;
mod facts;
#[cfg(feature = "runtime")]
pub mod host;
mod lex;
#[cfg(feature = "runtime")]
pub mod lower;
mod modes;
mod number;
mod parse;
mod resolve;
#[cfg(target_arch = "wasm32")]
mod wasm_api;

#[cfg(feature = "runtime")]
pub use direct::{run_file, try_run_direct};
#[cfg(feature = "runtime")]
pub use host::LuaHost;
#[cfg(feature = "runtime")]
pub use lower::compile_lua;
use std::path::{Path, PathBuf};

pub use modes::{Modes, Options};

/// A compile error with the line it was found on (0 when the line is not known), and how
/// many source bytes settle it: a source that extends those bytes has the same error, as Lua's
/// lexer, reading incrementally, would have read no further (`load` with a reader stops there).
/// It is past the source's length when the error rests on where the source ends.
#[derive(Debug)]
pub struct Error {
    pub line: u32,
    pub message: String,
    pub reach: usize,
}

impl Error {
    /// An error the whole source settles.
    pub fn new(line: u32, message: &str) -> Self {
        Error::settled(line, message.to_owned(), usize::MAX)
    }

    pub fn settled(line: u32, message: String, reach: usize) -> Self {
        Error { line, message, reach }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.line, self.message)
    }
}

/// The Lua base library, ahead of every lowered program.
const PRELUDE: [&str; 12] = [
    include_str!("prelude.js"),
    include_str!("prelude_string.js"),
    include_str!("prelude_lib.js"),
    include_str!("prelude_env.js"),
    include_str!("prelude_coroutine.js"),
    include_str!("prelude_package.js"),
    include_str!("prelude_debug.js"),
    include_str!("prelude_errors.js"),
    include_str!("prelude_stream.js"),
    include_str!("prelude_io.js"),
    include_str!("prelude_os.js"),
    include_str!("prelude_gc.js"),
];

/// A chunk parsed, resolved and analyzed: what lowering reads.
struct Analyzed {
    chunk: ast::Function,
    facts: facts::Facts,
}

fn analyze(source: &[u8]) -> Result<Analyzed, Error> {
    let (chunk, slots) = parse::parse_chunk(lex::tokenize(source)?, source)?;
    let facts = facts::Facts::analyze(&chunk, slots);
    Ok(Analyzed { chunk, facts })
}

impl Analyzed {
    /// The emitter for this chunk under `options`: the chunk's own demands (`Facts::modes`)
    /// join the program's modes, so a chunk that mentions `coroutine` or `setfenv` is lowered
    /// for it wherever it is compiled.
    fn emitter(&self, options: Options) -> emit::Emitter<'_> {
        emit::Emitter::new(&self.facts, Options { modes: options.modes | self.facts.modes, ..options })
    }
}

/// Lower a chunk `load` compiles at run time to a JavaScript function expression taking its
/// varargs, under the running program's modes and as the chunk `options` names. A coroutine
/// may run the chunk, so with twins it has a twin itself.
pub fn lower_chunk(source: &[u8], options: Options) -> Result<String, Error> {
    let analyzed = analyze(source)?;
    analyzed.emitter(options).function(&analyzed.chunk)
}

/// Lower the program whose main chunk is `main`. Every other `.lua` file beside it is a
/// module `require` can load by its file stem; `script` and `args` become `arg`. `compiler` is
/// the WebAssembly build of this crate, which the library's `load` runs. The main chunk is
/// chunk 0 of the library's chunk table, the modules follow in order.
///
/// The program's modes (`Modes`) are decided over every chunk the compiler sees, the main
/// chunk and the modules: each mode is on when some chunk demands it. The running program
/// keeps them in `$modes`, which `load` passes to `compile` (`setfenv` turns environments on
/// when it first runs). A program that demands none is lowered exactly as without them, and
/// pays nothing for them.
pub fn lower_program(main: &Path, compiler: &Path) -> Result<String, String> {
    let dir = main.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let main_chunk = analyze_file(main)?;
    let modules: Vec<Module> = module_paths(dir, main)?.into_iter().filter_map(Module::new).collect();
    let modes = std::iter::once(&main_chunk)
        .chain(modules.iter().filter_map(|m| m.chunk.as_ref().ok()))
        .fold(Modes::default(), |modes, chunk| modes | chunk.facts.modes);
    let mut out = program_header(compiler, modes);
    out.push_str(&PRELUDE.concat());
    out.push_str(&chunk_table(main, &modules));
    for (index, module) in (1..).zip(&modules) {
        out.push_str(&module.definition(Options { modes, chunk: index }));
    }
    out.push_str(&format!(
        "$run({}, {}, process.argv.slice(2));\n",
        lower_hosted(&main_chunk, main, Options { modes, chunk: 0 })?,
        emit::string_literal(main.to_string_lossy().as_bytes())
    ));
    Ok(out)
}

/// The constants the library reads ahead of it: where the compiler is, the program's modes,
/// and how an options word for `compile` packs them (`Options`).
fn program_header(compiler: &Path, modes: Modes) -> String {
    format!(
        "const $luacPath = {};\nlet $modes = {};\nconst $ENVIRONMENTS = {};\nconst $MODE_BITS = {};\n",
        emit::string_literal(compiler.to_string_lossy().as_bytes()),
        modes.bits(),
        Modes::ENVIRONMENTS.bits(),
        Options::MODE_BITS,
    )
}

/// The library's chunk table from the program's files: the main chunk, then the modules.
fn chunk_table(main: &Path, modules: &[Module]) -> String {
    let names = std::iter::once(main).chain(modules.iter().map(|m| m.path.as_path())).map(chunk_name);
    format!("$chunks.push({});\n", names.collect::<Vec<_>>().join(", "))
}

/// A file chunk's name as a string literal: `@` and its path (`lua.c`, `luaL_loadfile`).
fn chunk_name(path: &Path) -> String {
    emit::string_literal(format!("@{}", path.display()).as_bytes())
}

/// A module file `require` loads by its stem.
struct Module {
    stem: String,
    path: PathBuf,
    chunk: Result<Analyzed, String>,
}

impl Module {
    /// The module at `path`, or `None` when it has no stem to name it by.
    fn new(path: PathBuf) -> Option<Module> {
        let stem = path.file_stem()?.to_str()?.to_owned();
        let chunk = analyze_file(&path);
        Some(Module { stem, path, chunk })
    }

    /// `$modules[stem] = …`; a module that does not compile is reported only if it is required.
    fn definition(&self, options: Options) -> String {
        let body = self.chunk.as_ref().map_err(String::clone).and_then(|m| lower_hosted(m, &self.path, options));
        let body = body.unwrap_or_else(|error| format!("function () {{ $err({}); }}", emit::string_literal(error.as_bytes())));
        format!("$modules[{}] = {body};\n", emit::string_literal(self.stem.as_bytes()))
    }
}

/// The `.lua` files beside `main`, sorted, each a module `require` can load.
fn module_paths(dir: &Path, main: &Path) -> Result<Vec<PathBuf>, String> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "lua") && p != main)
        .collect();
    entries.sort();
    Ok(entries)
}

/// A source file analyzed; an error names the file.
fn analyze_file(path: &Path) -> Result<Analyzed, String> {
    let source = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    analyze(&source).map_err(|e| format!("{}:{e}", path.display()))
}

/// A chunk the host runs (`$run`, `require`) from the file at `path`, lowered to a function
/// expression; an error names the file.
fn lower_hosted(chunk: &Analyzed, path: &Path, options: Options) -> Result<String, String> {
    chunk.emitter(options).chunk(&chunk.chunk).map_err(|e| format!("{}:{e}", path.display()))
}
