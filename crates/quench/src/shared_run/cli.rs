//! The development CLI's command line: its startup refusals, the scan of its arguments, and the
//! input, mode and execution that scan selects.

use super::cli_args::{
    check_cli_source, check_startup_environment, cli_usage_error, run_shared_test_cli,
    validate_permission_cli_args, warn_permission_cli_args,
};
use super::cli_help::{print_bash_completion, print_cli_help};
use super::cli_scan::CliScan;
use super::*;

/// The index of the first guest argument in argv: the executable and the entry's path precede it.
const GUEST_ARGV_START: usize = 2;

/// The status of a command line that its startup environment or its options refuse before any
/// entry is read.
fn startup_refusal(args: &[String]) -> Result<Option<ExitCode>, String> {
    if let Some(status) = check_startup_environment(args)? {
        return Ok(Some(status));
    }
    if let Some(status) = validate_permission_cli_args(args) {
        return Ok(Some(status));
    }
    warn_permission_cli_args(args);
    if let Some(status) = validate_bench_cli_args(args) {
        return Ok(Some(status));
    }
    if args.iter().any(|argument| argument == "--bench") {
        // Node's benchmark runner has no Rust implementation.
        return Ok(Some(cli_usage_error("--bench is not supported")));
    }
    Ok(None)
}

/// The status of a command line that runs the test coordinator, prints completion or help, or
/// names both `--check` and an inline source.
fn command_exit(args: &[String], check: bool) -> Result<Option<ExitCode>, String> {
    if args.iter().any(|argument| argument == "--test") {
        return run_shared_test_cli(args).map(Some);
    }
    if args
        .first()
        .is_some_and(|argument| argument == "--completion-bash")
    {
        print_bash_completion();
        return Ok(Some(ExitCode::SUCCESS));
    }
    let has_eval = args.iter().any(|argument| {
        matches!(argument.as_str(), "-e" | "--eval") || argument.starts_with("--eval=")
    });
    if check && has_eval {
        return Ok(Some(cli_usage_error(
            "either --check or --eval can be used, not both",
        )));
    }
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        print_cli_help();
        // Quench's own options follow Node's.
        println!(
            "quench [--no-jit|--b-jit|--u-jit] [{}] [-e CODE|SCRIPT]",
            crate::host::hmr::FLAG
        );
        return Ok(Some(ExitCode::SUCCESS));
    }
    Ok(None)
}

/// The status of input that the flags it was given refuse: `--print` with ESM input, or a
/// watch with inline source.
fn input_refusal(print: bool, input_type_module: bool, input: &SharedInput) -> Option<ExitCode> {
    if print && input_type_module {
        eprintln!("--print cannot be used with ESM input");
        return Some(ExitCode::FAILURE);
    }
    if matches!(
        input,
        SharedInput::Eval { exec_argv, .. } | SharedInput::Stdin { exec_argv, .. }
            if crate::host::hmr::requested(exec_argv)
    ) {
        eprintln!("{} requires a script file", crate::host::hmr::FLAG);
        return Some(ExitCode::FAILURE);
    }
    None
}

/// The status of a script the residual analysis runs in this process, when it runs one: the
/// default and UltraJIT modes run a script as its compiled program (the Cranelift specializer
/// over the whole closed program), before any engine starts (`aot::run_residual`).
#[cfg(feature = "native-execution")]
fn residual_status(
    input: &SharedInput,
    interactive: bool,
    jit_mode: Option<quench_runtime::JitMode>,
    argv: &[String],
) -> Option<ExitCode> {
    if let (
        None | Some(quench_runtime::JitMode::UltraOnly),
        false,
        SharedInput::File {
            path,
            exec_argv,
            goal: EntryGoal::Node,
        },
    ) = (jit_mode, interactive, input)
    {
        enable_loading_frontends();
        if let (true, Some(status)) = (
            exec_argv.is_empty(),
            crate::aot::run_residual(path, argv.get(GUEST_ARGV_START..).unwrap_or_default()),
        ) {
            return Some(ExitCode::from(status as u8));
        }
    }
    None
}

/// Parse the development CLI's entry form and route it through `execute_shared`. The
/// caller's process exits once this returns, so the entry's runtime is ended for that exit.
pub fn run_shared_cli(arguments: impl IntoIterator<Item = String>) -> Result<ExitCode, String> {
    crate::host::resident_pages::map_touched_pages_only();
    let args = arguments.into_iter().collect::<Vec<_>>();
    let check = args
        .iter()
        .any(|argument| matches!(argument.as_str(), "-c" | "--check"));
    if let Some(status) = startup_refusal(&args)? {
        return Ok(status);
    }
    if let Some(status) = command_exit(&args, check)? {
        return Ok(status);
    }
    let mut scan = CliScan::new();
    if let Some(status) = scan.scan(&args)? {
        return Ok(status);
    }
    select_memory_policy();
    if scan.interactive && scan.input_type_module {
        eprintln!("Cannot specify --input-type for REPL");
        return Ok(ExitCode::FAILURE);
    }
    let input = scan.selected_input()?;
    // `-i` keeps `--interactive` in execArgv; the host starts the REPL before the entry
    // (`repl::start_interactive`).
    if check {
        return check_cli_source(&input);
    }
    if let Some(status) = input_refusal(scan.print, scan.input_type_module, &input) {
        return Ok(status);
    }
    run_selected(scan, input)
}

/// Runs a compatible `.lua` entry directly through `quench-lua`'s bytecode builder and `LuaHost`.
fn direct_lua_status(
    input: &SharedInput,
    interactive: bool,
    jit_mode: Option<quench_runtime::JitMode>,
    argv: &[String],
) -> Option<ExitCode> {
    if interactive {
        return None;
    }
    let SharedInput::File {
        path,
        exec_argv,
        goal: EntryGoal::Node,
    } = input
    else {
        return None;
    };
    if !exec_argv.is_empty() || path.extension().and_then(|e| e.to_str()) != Some("lua") {
        return None;
    }
    let mode = jit_mode.unwrap_or_default();
    mode.set_process_mode();
    let guest_args = argv.get(GUEST_ARGV_START..).unwrap_or_default();
    match quench_lua::try_run_direct(path, guest_args, mode.execution_mode()) {
        Ok(Some(())) => Some(ExitCode::SUCCESS),
        Ok(None) => None,
        Err(message) => {
            eprintln!("{message}");
            Some(ExitCode::FAILURE)
        }
    }
}

/// Runs the selected entry: its residual program when the analysis runs it in this process,
/// else on an engine under the JIT mode the command line chose.
fn run_selected(mut scan: CliScan, input: SharedInput) -> Result<ExitCode, String> {
    let executable = executable_path().map_err(|error| error.to_string())?;
    let mut argv = vec![executable.to_string_lossy().into_owned()];
    argv.append(&mut scan.guest_arguments);
    if let Some(status) = direct_lua_status(&input, scan.interactive, scan.jit_mode, &argv) {
        return Ok(status);
    }
    #[cfg(feature = "native-execution")]
    if let Some(status) = residual_status(&input, scan.interactive, scan.jit_mode, &argv) {
        return Ok(status);
    }
    let mode = scan.jit_mode.unwrap_or_default();
    mode.set_process_mode();
    execute_shared_with_teardown(input, argv, mode.execution_mode(), Teardown::ProcessExit)
        .map(SharedCompletion::exit_code)
}
