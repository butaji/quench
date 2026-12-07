//! Lua 5.1 frontend: lex, parse and resolve Lua source, then lower it onto the engine's
//! JavaScript goal (`emit`), where every Quench tier runs it. The Lua base library travels
//! with the program (`prelude.js`, `prelude_lib.js`, `prelude_coroutine.js`).

mod ast;
mod bitset;
mod emit;
mod facts;
mod lex;
mod number;
mod parse;
mod resolve;
#[cfg(target_arch = "wasm32")]
mod wasm_api;

use std::path::{Path, PathBuf};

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
const PRELUDE: [&str; 3] =
    [include_str!("prelude.js"), include_str!("prelude_lib.js"), include_str!("prelude_coroutine.js")];

/// A parsed and resolved chunk with the facts its lowering reads.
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

fn analyze_file(path: &Path) -> Result<Analyzed, String> {
    std::fs::read(path).map_err(|e| e.to_string()).and_then(|s| analyze(&s).map_err(|e| e.to_string()))
}

/// Lower a chunk `load` compiles at run time to a JavaScript function expression taking its
/// varargs. It carries generator twins when its program does (`program_twins`) or when it
/// mentions `coroutine` itself; a coroutine may run the chunk, so it has a twin itself.
pub fn lower_chunk(source: &[u8], program_twins: bool) -> Result<String, Error> {
    let Analyzed { chunk, facts } = analyze(source)?;
    let twins = program_twins || facts.mentions_coroutine;
    emit::Emitter::new(&facts, twins).function(&chunk)
}

/// Lower the program whose main chunk is `main`. Every other `.lua` file beside it is a
/// module `require` can load by its file stem; `script` and `args` become `arg`. `compiler` is
/// the WebAssembly build of this crate, which the library's `load` runs.
///
/// Generator twins (`emit/twin.rs`) are emitted only when some chunk of the program, the main
/// chunk or a module, mentions the global `coroutine`; chunks `load` compiles then carry them
/// too (`$twinChunks`). A program that never mentions coroutines is lowered exactly as it is
/// without them, and pays nothing for them.
pub fn lower_program(main: &Path, compiler: &Path) -> Result<String, String> {
    let dir = main.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let source = std::fs::read(main).map_err(|e| format!("{}: {e}", main.display()))?;
    let main_chunk = analyze(&source).map_err(|e| format!("{}:{e}", main.display()))?;
    let modules = analyze_modules(dir, main)?;
    let twins = std::iter::once(&main_chunk)
        .chain(modules.iter().filter_map(|(_, module)| module.as_ref().ok()))
        .any(|analyzed| analyzed.facts.mentions_coroutine);
    let mut out = format!(
        "const $luacPath = {};\nconst $twinChunks = {twins};\n",
        emit::string_literal(compiler.to_string_lossy().as_bytes())
    );
    out.push_str(&PRELUDE.concat());
    for (path, module) in &modules {
        if let Some(definition) = module_definition(path, module, twins) {
            out.push_str(&definition);
        }
    }
    out.push_str(&main_definition(main, &main_chunk, twins)?);
    Ok(out)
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

/// Each module beside `main` with its analysis, or the error that keeps it from compiling.
fn analyze_modules(dir: &Path, main: &Path) -> Result<Vec<(PathBuf, Result<Analyzed, String>)>, String> {
    let modules = module_paths(dir, main)?.into_iter().map(|path| {
        let module = analyze_file(&path);
        (path, module)
    });
    Ok(modules.collect())
}

/// A chunk the host runs (`$run`, `require`), lowered to a function expression.
fn lower_hosted(analyzed: &Analyzed, twins: bool) -> Result<String, String> {
    emit::Emitter::new(&analyzed.facts, twins).chunk(&analyzed.chunk).map_err(|e| e.to_string())
}

/// `$modules[stem] = …` for a module file, or `None` when it has no stem to name it by.
fn module_definition(path: &Path, module: &Result<Analyzed, String>, twins: bool) -> Option<String> {
    let stem = path.file_stem().and_then(|s| s.to_str())?;
    // A module that does not compile is reported only if it is required.
    let body = match module.as_ref().map_err(String::clone).and_then(|m| lower_hosted(m, twins)) {
        Ok(body) => body,
        Err(error) => format!("function () {{ $err({}); }}", emit_error_literal(path, &error)),
    };
    Some(format!("$modules[{}] = {body};\n", emit::string_literal(stem.as_bytes())))
}

/// The call that runs the main chunk with the process arguments.
fn main_definition(main: &Path, chunk: &Analyzed, twins: bool) -> Result<String, String> {
    let body = lower_hosted(chunk, twins).map_err(|e| format!("{}:{e}", main.display()))?;
    Ok(format!(
        "$run({body}, {}, process.argv.slice(2));\n",
        emit::string_literal(main.to_string_lossy().as_bytes())
    ))
}

fn emit_error_literal(path: &Path, error: &str) -> String {
    emit::string_literal(format!("{}:{error}", path.display()).as_bytes())
}
