//! Lua 5.1 frontend: lex, parse and resolve Lua source, then lower it onto the engine's
//! JavaScript goal (`emit`), where every Quench tier runs it. The Lua base library travels
//! with the program (`prelude.js`, `prelude_lib.js`, `prelude_coroutine.js`,
//! `prelude_package.js`).

mod ast;
mod bitset;
mod emit;
mod facts;
mod lex;
mod modes;
mod number;
mod parse;
mod resolve;
#[cfg(target_arch = "wasm32")]
mod wasm_api;

use std::path::{Path, PathBuf};

pub use modes::Modes;

/// A compile error with the line it was found on (0 when the line is not known).
#[derive(Debug)]
pub struct Error {
    pub line: u32,
    pub message: String,
}

impl Error {
    pub fn new(line: u32, message: &str) -> Self {
        Error { line, message: message.to_owned() }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.line, self.message)
    }
}

/// The Lua base library, ahead of every lowered program.
const PRELUDE: [&str; 4] = [
    include_str!("prelude.js"),
    include_str!("prelude_lib.js"),
    include_str!("prelude_coroutine.js"),
    include_str!("prelude_package.js"),
];

/// A chunk parsed, resolved and analyzed: what lowering reads.
struct Analyzed {
    chunk: ast::Function,
    facts: facts::Facts,
}

fn analyze(source: &[u8]) -> Result<Analyzed, Error> {
    let mut chunk = parse::parse_chunk(lex::tokenize(source)?)?;
    let slots = resolve::resolve(&mut chunk);
    let facts = facts::Facts::analyze(&chunk, slots);
    Ok(Analyzed { chunk, facts })
}

impl Analyzed {
    /// The emitter for this chunk in a program lowered with `program` modes: the chunk's own
    /// demands (`Facts::modes`) join the program's, so a chunk that mentions `coroutine` or
    /// `setfenv` is lowered for it wherever it is compiled.
    fn emitter(&self, program: Modes) -> emit::Emitter<'_> {
        emit::Emitter::new(&self.facts, program | self.facts.modes)
    }
}

/// Lower a chunk `load` compiles at run time to a JavaScript function expression taking its
/// varargs, under the running program's `program` modes (`Modes::bits`). A coroutine may run
/// the chunk, so with twins it has a twin itself.
pub fn lower_chunk(source: &[u8], program: Modes) -> Result<String, Error> {
    let analyzed = analyze(source)?;
    analyzed.emitter(program).function(&analyzed.chunk)
}

/// Lower the program whose main chunk is `main`. Every other `.lua` file beside it is a
/// module `require` can load by its file stem; `script` and `args` become `arg`. `compiler` is
/// the WebAssembly build of this crate, which the library's `load` runs.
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
    let mut out = format!(
        "const $luacPath = {};\nlet $modes = {};\nconst $ENVIRONMENTS = {};\n",
        emit::string_literal(compiler.to_string_lossy().as_bytes()),
        modes.bits(),
        Modes::ENVIRONMENTS.bits(),
    );
    out.push_str(&PRELUDE.concat());
    for module in &modules {
        out.push_str(&module.definition(modes));
    }
    out.push_str(&format!(
        "$run({}, {}, process.argv.slice(2));\n",
        lower_hosted(&main_chunk, main, modes)?,
        emit::string_literal(main.to_string_lossy().as_bytes())
    ));
    Ok(out)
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
    fn definition(&self, modes: Modes) -> String {
        let body = self.chunk.as_ref().map_err(String::clone).and_then(|m| lower_hosted(m, &self.path, modes));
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
fn lower_hosted(chunk: &Analyzed, path: &Path, modes: Modes) -> Result<String, String> {
    chunk.emitter(modes).chunk(&chunk.chunk).map_err(|e| format!("{}:{e}", path.display()))
}
