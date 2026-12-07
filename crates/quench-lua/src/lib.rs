//! Lua 5.1 frontend: lex, parse and resolve Lua source, then lower it onto the engine's
//! JavaScript goal (`emit`), where every Quench tier runs it. The Lua base library travels
//! with the program (`prelude.js`, `prelude_lib.js`).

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
const PRELUDE: [&str; 2] = [include_str!("prelude.js"), include_str!("prelude_lib.js")];

/// Lower one chunk to a JavaScript function expression taking its varargs.
pub fn lower_chunk(source: &[u8]) -> Result<String, Error> {
    let mut chunk = parse::parse_chunk(lex::tokenize(source)?)?;
    let slots = resolve::resolve(&mut chunk);
    let facts = facts::Facts::analyze(&chunk, slots);
    emit::Emitter::new(&facts).function(&chunk)
}

/// Lower the program whose main chunk is `main`. Every other `.lua` file beside it is a
/// module `require` can load by its file stem; `script` and `args` become `arg`. `compiler` is
/// the WebAssembly build of this crate, which the library's `load` runs.
pub fn lower_program(main: &Path, compiler: &Path) -> Result<String, String> {
    let dir = main.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let mut out = format!(
        "const $luacPath = {};\n",
        emit::string_literal(compiler.to_string_lossy().as_bytes())
    );
    out.push_str(&PRELUDE.concat());
    for path in module_paths(dir, main)? {
        if let Some(definition) = module_definition(&path) {
            out.push_str(&definition);
        }
    }
    out.push_str(&main_definition(main)?);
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

/// `$modules[stem] = …` for a module file, or `None` when it has no stem to name it by.
fn module_definition(path: &Path) -> Option<String> {
    let stem = path.file_stem().and_then(|s| s.to_str())?;
    // A module that does not compile is reported only if it is required.
    let body = match std::fs::read(path).map_err(|e| e.to_string()).and_then(|s| lower_chunk(&s).map_err(|e| e.to_string())) {
        Ok(body) => body,
        Err(error) => format!("function () {{ $err({}); }}", emit_error_literal(path, &error)),
    };
    Some(format!("$modules[{}] = {body};\n", emit::string_literal(stem.as_bytes())))
}

/// The call that runs the main chunk with the process arguments.
fn main_definition(main: &Path) -> Result<String, String> {
    let source = std::fs::read(main).map_err(|e| format!("{}: {e}", main.display()))?;
    let body = lower_chunk(&source).map_err(|e| format!("{}:{e}", main.display()))?;
    Ok(format!(
        "$run({body}, {}, process.argv.slice(2));\n",
        emit::string_literal(main.to_string_lossy().as_bytes())
    ))
}

fn emit_error_literal(path: &Path, error: &str) -> String {
    emit::string_literal(format!("{}:{error}", path.display()).as_bytes())
}
