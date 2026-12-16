use super::*;
use quench_harness::verdict::Verdict;
use std::process::ExitCode;

/// Both runner binaries consume this private mode before parsing public options.
pub fn worker_entry(arguments: &[String]) -> Option<ExitCode> {
    if arguments.first().map(String::as_str) != Some(WORKER_OPTION) {
        // Fixtures can launch process.argv[0], which is this embedding
        // executable. Its children must execute the requested Node entry,
        // rather than interpreting those arguments as a suite invocation.
        std::env::var_os(quench::shared_run::CHILD_RUNNER_ENV)?;
        if let Some(executable) = std::env::var_os(NODE_TEST_EXECUTABLE_ENV) {
            return Some(exec_selected_cli(arguments, &executable));
        }
        return Some(run_shared_replacement(arguments));
    }
    fixture_worker(arguments)
}

/// Replace this process with the selected CLI, preserving its process identity.
#[cfg(unix)]
fn exec_selected_cli(arguments: &[String], executable: &std::ffi::OsStr) -> ExitCode {
    use std::os::unix::process::CommandExt;
    let current = std::env::current_exe().and_then(std::fs::canonicalize);
    let selected = std::fs::canonicalize(executable);
    if matches!((&current, &selected), (Ok(current), Ok(selected)) if current == selected) {
        eprintln!("{NODE_TEST_EXECUTABLE_ENV} must select a distinct CLI");
        return ExitCode::from(2);
    }
    let error = Command::new(executable).args(arguments).exec();
    eprintln!("external Node-compatible CLI: {error}");
    ExitCode::from(1)
}

#[cfg(not(unix))]
fn exec_selected_cli(_arguments: &[String], _executable: &std::ffi::OsStr) -> ExitCode {
    eprintln!("{NODE_TEST_EXECUTABLE_ENV} requires Unix exec for process parity");
    ExitCode::from(2)
}

/// Run the shared CLI in place of a Node worker and record its outcome for the case.
fn run_shared_replacement(arguments: &[String]) -> ExitCode {
    let code = match quench::shared_run::run_shared_cli(arguments.iter().cloned()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    };
    if let Some(result_path) = std::env::var_os(CASE_RESULT_ENV) {
        if let Err(error) = write_replacement_result(&result_path, code) {
            eprintln!("write replaced Node worker result: {error}");
            return ExitCode::from(2);
        }
    }
    code
}

fn write_replacement_result(result_path: &std::ffi::OsStr, code: ExitCode) -> Result<(), String> {
    let outcome = if code == ExitCode::SUCCESS {
        Verdict::Pass
    } else {
        Verdict::Fail {
            reason: format!("process replacement exited with {code:?}"),
        }
    };
    let bytes = serde_json::to_vec(&outcome).map_err(|error| error.to_string())?;
    fs::write(result_path, bytes).map_err(|error| error.to_string())
}

/// Run one fixture file in the worker process and write its outcome to the result path.
fn fixture_worker(arguments: &[String]) -> Option<ExitCode> {
    let [_, fixture, result] = arguments else {
        eprintln!("invalid Node case-worker invocation");
        return Some(ExitCode::from(2));
    };
    #[cfg(target_os = "linux")]
    if let Err(error) = enable_child_subreaper() {
        eprintln!("enable fixture-worker reaping: {error}");
        return Some(ExitCode::from(1));
    }
    let outcome = crate::shared_runner::run_file(Path::new(fixture));
    #[cfg(target_os = "linux")]
    cleanup_adopted_children();
    let code = match &outcome {
        Verdict::Pass | Verdict::Skip { .. } | Verdict::GuestExit { .. } => ExitCode::SUCCESS,
        Verdict::Fail { .. } | Verdict::Timeout | Verdict::Crash | Verdict::Unclassified => {
            ExitCode::from(1)
        }
    };
    let write = serde_json::to_vec(&outcome)
        .map_err(|error| error.to_string())
        .and_then(|bytes| fs::write(result, bytes).map_err(|error| error.to_string()));
    Some(match write {
        Ok(()) => code,
        Err(error) => {
            eprintln!("write Node worker result: {error}");
            ExitCode::from(2)
        }
    })
}
