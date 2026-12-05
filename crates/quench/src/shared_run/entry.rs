//! The entry a run executes: its source, name, kind, goal and file, read from the input
//! the CLI or an embedder names.

use super::*;


/// What a run executes: its source and the name and kind it compiles under, the CommonJS entry
/// path, the execution arguments, the goal and the entry file.
pub(super) struct EntryPoint {
    pub(super) source: String,
    pub(super) name: String,
    pub(super) kind: SourceKind,
    pub(super) commonjs_entry: Option<PathBuf>,
    pub(super) exec_argv: Vec<String>,
    pub(super) goal: EntryGoal,
    pub(super) file: Option<PathBuf>,
}

/// The entry `input` runs, with the source the host evaluates itself to log its completion
/// value (`print`), if any.
pub(super) fn entry_point(
    input: SharedInput,
    inline_source: crate::host::node_host::InlineSource,
) -> Result<(EntryPoint, Option<String>), String> {
    match input {
        SharedInput::Eval {
            source,
            goal,
            exec_argv,
            print: false,
        }
        | SharedInput::Stdin {
            source,
            goal,
            exec_argv,
        } => Ok((eval_entry(source, goal, exec_argv, inline_source), None)),
        SharedInput::Eval {
            source,
            exec_argv,
            print: true,
            ..
        } => Ok((print_entry(exec_argv, inline_source), Some(source))),
        SharedInput::File {
            path,
            exec_argv,
            goal,
        } => Ok((file_entry(path, exec_argv, goal)?, None)),
    }
}

/// The entry of an evaluated or piped source, named for the goal's compilation.
fn eval_entry(
    source: String,
    goal: EntryGoal,
    exec_argv: Vec<String>,
    inline_source: crate::host::node_host::InlineSource,
) -> EntryPoint {
    let name = if goal == EntryGoal::Module {
        std::env::current_dir()
            .map(|cwd| cwd.join("[eval1]").to_string_lossy().into_owned())
            .unwrap_or_else(|_| "[eval1]".to_owned())
    } else {
        inline_source.compilation_name().to_owned()
    };
    let kind = match goal {
        EntryGoal::Module => SourceKind::Module,
        EntryGoal::Node | EntryGoal::CommonJs => SourceKind::Script,
    };
    EntryPoint {
        source,
        name,
        kind,
        commonjs_entry: None,
        exec_argv,
        goal,
        file: None,
    }
}

/// The entry of a `--print` evaluation: the host evaluates the source itself, so the entry is
/// empty.
fn print_entry(
    exec_argv: Vec<String>,
    inline_source: crate::host::node_host::InlineSource,
) -> EntryPoint {
    EntryPoint {
        source: String::new(),
        name: inline_source.compilation_name().to_owned(),
        kind: SourceKind::Script,
        commonjs_entry: None,
        exec_argv,
        goal: EntryGoal::Node,
        file: None,
    }
}

/// The entry of a file: its path resolved, its kind and source read.
fn file_entry(
    path: PathBuf,
    exec_argv: Vec<String>,
    goal: EntryGoal,
) -> Result<EntryPoint, String> {
    let addons_enabled = !exec_argv.iter().any(|argument| argument == "--no-addons");
    let path = crate::host::shared_vm::commonjs::entry_path(&path, addons_enabled)?;
    // Detection-first for an undeclared `.js` entry: the goal picks the program that
    // runs (an ES module main is a different program from the CommonJS entry, which
    // only the loader can compile). Compile-first here would load a top-level-await
    // entry as a required module, not as the main, so its `require.main` and `this`
    // would change. Cost: one parse of the entry beyond the loader's own compile.
    let kind = match goal {
        EntryGoal::Node => NodeHost::source_kind(&path)?,
        EntryGoal::CommonJs => SourceKind::Script,
        EntryGoal::Module => SourceKind::Module,
    };
    let is_module = kind == SourceKind::Module;
    let typed_module =
        is_module && TypeScriptFile::of(&path).is_some_and(TypeScriptFile::loads_as_module);
    let source = file_entry_source(&path, is_module, typed_module)?;
    let name = if typed_module {
        TYPESCRIPT_MODULE_ENTRY_NAME.into()
    } else {
        path.to_string_lossy().into_owned()
    };
    let commonjs_entry = if is_module { None } else { Some(path.clone()) };
    Ok(EntryPoint {
        source,
        name,
        kind,
        commonjs_entry,
        exec_argv,
        goal,
        file: Some(path),
    })
}

/// The source a file entry evaluates: a facade for a WebAssembly module, an import of a
/// TypeScript module's file URL, the text of another module, and nothing for a script.
fn file_entry_source(path: &Path, is_module: bool, typed_module: bool) -> Result<String, String> {
    let wasm = path
        .extension()
        .is_some_and(|extension| extension == "wasm");
    if is_module && wasm {
        Ok(crate::host::shared_vm::esm_wasm::entry_facade(path)?)
    } else if typed_module {
        let url = url::Url::from_file_path(path).map_err(|_| "invalid module file URL")?;
        Ok(format!(
            "import {};",
            serde_json::to_string(url.as_str()).map_err(|error| error.to_string())?
        ))
    } else if is_module {
        std::fs::read_to_string(path).map_err(|error| error.to_string())
    } else {
        Ok(String::new())
    }
}
