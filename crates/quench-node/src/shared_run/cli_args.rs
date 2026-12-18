//! The development CLI's startup checks, its test-coordinator hand-off, the source helpers of
//! its `--check` and eval paths, and the option values its usage errors name.

use super::*;

/// Checks a run's startup environment: its environment files, its `NODE_OPTIONS` and its
/// `--watch-kill-signal`. Where a check ends the run, the status it exits with.
pub(super) fn check_startup_environment(args: &[String]) -> Result<Option<ExitCode>, String> {
    let node_options = std::env::var("NODE_OPTIONS").ok();
    if node_options.is_some() || args.iter().any(|argument| argument.starts_with("--env-file")) {
        let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
        let warnings = match crate::modules::util_env::validate_startup_env_files(
            node_options.as_deref(),
            args,
            &cwd,
        ) {
            Ok(warnings) => warnings,
            Err(message) => {
                let executable = executable_text()?;
                eprintln!("{executable}: {message}");
                return Ok(Some(ExitCode::from(STARTUP_FAILURE_STATUS)));
            }
        };
        for warning in warnings {
            eprintln!("{warning}");
        }
        crate::modules::util_env::load_startup_env_files(node_options.as_deref(), args, &cwd);
    }
    if let Some(status) = check_node_options()? {
        return Ok(Some(status));
    }
    Ok(check_watch_kill_signal(args))
}

/// The executable's name as diagnostics print it.
fn executable_text() -> Result<String, String> {
    Ok(current_executable()
        .map_err(|error| error.to_string())?
        .to_string_lossy()
        .into_owned())
}

/// The status of a `NODE_OPTIONS` that names a disallowed option, when it does.
fn check_node_options() -> Result<Option<ExitCode>, String> {
    let Some(node_options) = std::env::var_os("NODE_OPTIONS") else {
        return Ok(None);
    };
    let Some(option) =
        crate::modules::cli_options::disallowed_node_option(&node_options.to_string_lossy())
    else {
        return Ok(None);
    };
    // Diagnostics name the executable that was actually invoked.
    // In the parallel harness this may be run-parallel itself; the
    // process.execPath compatibility projection can intentionally
    // point at its colocated quench sibling instead.
    let executable = executable_text()?;
    eprintln!("{executable}: {option} is not allowed in NODE_OPTIONS");
    Ok(Some(ExitCode::from(STARTUP_FAILURE_STATUS)))
}

/// The status of a `--watch-kill-signal` that names no signal, when it names none.
fn check_watch_kill_signal(args: &[String]) -> Option<ExitCode> {
    let signal = cli_option_value(args, "--watch-kill-signal")?;
    if crate::modules::process_signals_state::SIGNALS
        .iter()
        .any(|(name, _)| *name == signal)
    {
        return None;
    }
    eprintln!(
        "TypeError [{}]: Unknown signal: {signal}",
        crate::modules::codes::UNKNOWN_SIGNAL.as_str()
    );
    Some(ExitCode::FAILURE)
}

/// Enter the test coordinator (`test_runner::cli`), separating startup/test options from
/// file patterns.
pub(super) fn run_shared_test_cli(args: &[String]) -> Result<ExitCode, String> {
    let test_index = args
        .iter()
        .position(|argument| argument == "--test")
        .expect("test mode was checked by caller");
    let mut exec_argv = Vec::new();
    let mut patterns = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        if argument == "--" {
            patterns.extend(args[index + 1..].iter().cloned());
            break;
        }
        if argument == "--test" {
            // The coordinator reads its mode and additional runner options
            // from process.execArgv, just as Node's normal CLI bootstrap does.
            exec_argv.push(argument.clone());
        } else if argument.starts_with('-') {
            exec_argv.push(argument.clone());
            if takes_cli_value(argument) {
                if let Some(value) = args.get(index + 1) {
                    exec_argv.push(value.clone());
                    index += 1;
                }
            }
        } else if index > test_index {
            patterns.push(argument.clone());
        }
        index += 1;
    }

    let reporter = cli_option_value(&exec_argv, "--test-reporter");
    Ok(crate::modules::test_runner::cli::run(
        &patterns, &exec_argv, reporter,
    ))
}

fn takes_cli_value(argument: &str) -> bool {
    if argument.contains('=') {
        return false;
    }
    crate::modules::cli_options::takes_string_value(argument)
        || matches!(
            argument,
            "--input-type"
                | "--trace-event-categories"
                | "--trace-event-file-pattern"
                | "-r"
                | "--require"
        )
}

pub(super) fn check_cli_source(input: &SharedInput) -> Result<ExitCode, String> {
    let (source, name, kind) = match input {
        SharedInput::Eval { source, goal, .. } | SharedInput::Stdin { source, goal, .. } => (
            source.as_str(),
            if matches!(input, SharedInput::Stdin { .. }) {
                "[stdin]".to_owned()
            } else {
                "[eval]".to_owned()
            },
            match goal {
                EntryGoal::Module => SourceKind::Module,
                EntryGoal::Node | EntryGoal::CommonJs => SourceKind::Script,
            },
        ),
        SharedInput::File { path, goal, .. } => {
            let source = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
            let name = path.to_string_lossy().into_owned();
            let kind = match goal {
                EntryGoal::Node => NodeHost::source_kind(path)?,
                EntryGoal::CommonJs => SourceKind::Script,
                EntryGoal::Module => SourceKind::Module,
            };
            return compile_cli_source(&source, &name, kind);
        }
    };
    compile_cli_source(source, &name, kind)
}

fn compile_cli_source(source: &str, name: &str, kind: SourceKind) -> Result<ExitCode, String> {
    match quench_runtime::Engine::compile(ExecutionRequest { source, name, kind }) {
        Ok(_) => Ok(ExitCode::SUCCESS),
        Err(diagnostics) => {
            for diagnostic in diagnostics {
                eprintln!("SyntaxError: {diagnostic}");
            }
            Ok(ExitCode::FAILURE)
        }
    }
}

/// Node lets a leading backslash escape an option-looking eval expression.
/// Keep the original spelling in execArgv but remove that CLI-only escape
/// before passing the source to the JavaScript parser.
pub(super) fn unescape_eval_option_source(source: String) -> String {
    source
        .strip_prefix("\\-")
        .map_or_else(|| source.clone(), |remainder| format!("-{remainder}"))
}

/// Permission allow-list options require Node's permission mode, even when
/// the requested path is otherwise valid.
pub(super) fn validate_permission_cli_args(args: &[String]) -> Option<ExitCode> {
    let requires_permission = args
        .iter()
        .take_while(|arg| arg.as_str() != "--")
        .any(|arg| {
            ["--allow-fs-read", "--allow-fs-write", "--allow-fs-vfs"]
                .iter()
                .any(|name| arg == name || arg.starts_with(&format!("{name}=")))
        });
    let has_permission = args
        .iter()
        .take_while(|arg| arg.as_str() != "--")
        .any(|arg| arg == "--permission" || arg == "--permission-audit");
    (requires_permission && !has_permission).then(|| {
        eprintln!(
            "TypeError [{}]: --permission is required",
            crate::modules::codes::MISSING_OPTION.as_str()
        );
        ExitCode::FAILURE
    })
}

/// Node warns when a write grant contains commas because the CLI no longer
/// interprets them as a list of separate paths. Preserve the warning while
/// still treating the full value as one path.
pub(super) fn warn_permission_cli_args(args: &[String]) {
    if std::env::var_os("NODE_NO_WARNINGS").is_some()
        || args
            .iter()
            .take_while(|argument| argument.as_str() != "--")
            .any(|argument| argument == "--no-warnings")
    {
        return;
    }
    for (index, argument) in args.iter().enumerate() {
        if argument == "--" {
            break;
        }
        let value = if let Some(value) = argument.strip_prefix("--allow-fs-write=") {
            Some(value)
        } else if argument == "--allow-fs-write" {
            args.get(index + 1).map(String::as_str)
        } else {
            None
        };
        if value.is_some_and(|value| value.contains(',')) {
            eprintln!(
                "Warning: The --allow-fs-write CLI flag has changed. Passing a comma-separated list of paths is no longer valid. Documentation can be found at https://nodejs.org/api/permissions.html#file-system-permissions"
            );
            return;
        }
    }
}

pub(super) fn cli_option_value<'a>(args: &'a [String], option: &str) -> Option<&'a str> {
    args.iter().enumerate().find_map(|(index, arg)| {
        if let Some((name, value)) = arg.split_once('=') {
            (name == option).then_some(value)
        } else if arg == option {
            args.get(index + 1).map(String::as_str)
        } else {
            None
        }
    })
}

pub(super) fn cli_executable_name() -> String {
    current_executable()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "quench".to_owned())
}

pub(super) fn cli_usage_error(message: &str) -> ExitCode {
    let executable = current_executable()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "quench".to_owned());
    eprintln!("{executable}: {message}");
    ExitCode::from(STARTUP_FAILURE_STATUS)
}

pub(super) fn read_cli_stdin() -> Result<String, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::io::stdin()
        .read_to_end(&mut bytes)
        .map_err(|error| format!("read stdin: {error}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
