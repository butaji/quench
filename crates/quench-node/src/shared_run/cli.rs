//! The development CLI's command line: its startup refusals, the scan of its arguments, and the
//! input, mode and execution that scan selects.

use super::cli_args::{
    check_cli_source, check_startup_environment, cli_usage_error, run_shared_test_cli,
    validate_permission_cli_args, warn_permission_cli_args,
};
use super::cli_help::{print_bash_completion, print_cli_help};
use super::cli_scan::CliScan;
use super::*;

/// Where the guest's own arguments start in `argv`: past the executable and the script.
#[cfg(feature = "native-execution")]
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
    if let Some(status) = print_exit(args) {
        return Ok(Some(status));
    }
    if check && has_eval(args) {
        return Ok(Some(cli_usage_error(
            "either --check or --eval can be used, not both",
        )));
    }
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        print_cli_help();
        return Ok(Some(ExitCode::SUCCESS));
    }
    Ok(None)
}

/// The command line's print-and-exit requests: bash completion and the JIT modes.
fn print_exit(args: &[String]) -> Option<ExitCode> {
    if args
        .first()
        .is_some_and(|argument| argument == "--completion-bash")
    {
        print_bash_completion();
        return Some(ExitCode::SUCCESS);
    }
    if args
        .first()
        .is_some_and(|argument| argument == "--print-modes")
    {
        quench_runtime::jit_mode::print_modes();
        return Some(ExitCode::SUCCESS);
    }
    None
}

/// Whether any argument asks for inline source, by `-e`, `--eval` or `--eval=CODE`.
fn has_eval(args: &[String]) -> bool {
    args.iter().any(|argument| {
        matches!(argument.as_str(), "-e" | "--eval") || argument.starts_with("--eval=")
    })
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

/// Callback to execute a closed-world AOT image before falling back to the shared engine.
pub type ImageRunner = fn(&Path, &[String]) -> Option<i32>;

/// Parse the development CLI's entry form and route it through `execute_shared`. The
/// caller's process exits once this returns, so the entry's runtime is ended for that exit.
pub fn run_shared_cli(arguments: impl IntoIterator<Item = String>) -> Result<ExitCode, String> {
    run_shared_cli_with_image_runner(arguments, None)
}

/// Parse the development CLI's entry form, trying `run_image` for closed-world AOT images first.
pub fn run_shared_cli_with_image_runner(
    arguments: impl IntoIterator<Item = String>,
    run_image: Option<ImageRunner>,
) -> Result<ExitCode, String> {
    crate::host::resident_pages::map_touched_pages_only();
    #[cfg(target_os = "linux")]
    initialize_cli_process_signals()
        .map_err(|error| format!("initialize CLI process signals: {error}"))?;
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
    run_selected(scan, input, run_image)
}

/// The status of a script the closed-world depth runs as its AOT image (`run_image`), when the projection compiles
/// it: a script runs as its image only where the cap allows `Depth::Closed`, before any engine starts; a refused
/// script runs on the engine. No run cap allows it yet: the cost layer chooses that depth per script.
#[cfg(feature = "native-execution")]
fn image_status(
    input: &SharedInput,
    interactive: bool,
    cap: quench_runtime::DepthCap,
    argv: &[String],
    run_image: Option<ImageRunner>,
) -> Option<ExitCode> {
    let run_image = run_image?;
    let (true, false, SharedInput::File { path, exec_argv, goal: EntryGoal::Node }) =
        (cap.allows(quench_rows::Depth::Closed), interactive, input)
    else {
        return None;
    };
    if !exec_argv.is_empty() {
        return None;
    }
    enable_loading_frontends();
    let status = run_image(path, argv.get(GUEST_ARGV_START..).unwrap_or_default())?;
    Some(ExitCode::from(status as u8))
}

/// Runs the selected entry on an engine under the JIT mode the command line chose.
fn run_selected(
    mut scan: CliScan,
    input: SharedInput,
    run_image: Option<ImageRunner>,
) -> Result<ExitCode, String> {
    quench_runtime::experiments::choose(scan.experiments)
        .map_err(|_| "development experiments were fixed before the command line".to_owned())?;
    if let Some(worker) = scan.ts_checker.take() {
        if !crate::host::ts_checker::choose(worker, scan.ts_facts_dir.take()) {
            return Err("the TypeScript checker was fixed before the command line".to_owned());
        }
    }
    let executable = executable_path().map_err(|error| error.to_string())?;
    let mut argv = vec![executable.to_string_lossy().into_owned()];
    argv.append(&mut scan.guest_arguments);
    let cap = scan.depth_cap.unwrap_or_default();
    #[cfg(feature = "native-execution")]
    if let Some(status) = image_status(&input, scan.interactive, cap, &argv, run_image) {
        return Ok(status);
    }
    #[cfg(not(feature = "native-execution"))]
    let _ = run_image;
    execute_shared_with_teardown(input, argv, quench_runtime::jit_mode::install(cap), Teardown::ProcessExit)
        .map(ImageExit::exit_code)
}
