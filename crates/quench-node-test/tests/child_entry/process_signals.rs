//! Node child-process conformance tests: process signals.

use super::*;
regression!(process_kill_matches_node_coercion_errors_and_mutable_native_hook);
regression!(process_signals_preserve_delivery_order_listener_lifetime_and_uncaught_identity);
regression!(exit_from_timer_abandons_remaining_callbacks_without_uncaught_exception);

fn ignore_signal_and_disable_cores(signal: libc::c_int) -> impl FnMut() -> std::io::Result<()> {
    move || {
        // SAFETY: `signal` and `setrlimit` only change this child before exec.
        if unsafe { libc::signal(signal, libc::SIG_IGN) } == libc::SIG_ERR {
            return Err(std::io::Error::last_os_error());
        }
        let limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &limit) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

fn observe_signal_exit(
    executable: &std::path::Path,
    name: &str,
    signal: libc::c_int,
) -> quench_node_test::case_process::CaseObservation {
    use std::os::unix::process::CommandExt;
    let mut command = Command::new(executable);
    command.args([
        "-e",
        "process.kill(process.pid,process.argv[1]);console.log('survived')",
        name,
    ]);
    if executable != std::path::Path::new("node") {
        command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
    }
    unsafe {
        command.pre_exec(ignore_signal_and_disable_cores(signal));
    }
    quench_node_test::case_process::observe_command(command, Duration::from_secs(10)).unwrap()
}

#[cfg(target_os = "linux")]
#[test]
fn cli_signal_defaults_reset_inherited_ignores_before_vm_workers_start() {
    let runner = std::path::PathBuf::from(env!("CARGO_BIN_EXE_run-parallel"));
    let cli = runner.with_file_name("quench");
    for (name, signal) in [
        ("SIGINT", libc::SIGINT),
        ("SIGQUIT", libc::SIGQUIT),
        ("SIGTERM", libc::SIGTERM),
    ] {
        for executable in [
            std::path::PathBuf::from("node"),
            runner.clone(),
            cli.clone(),
        ] {
            let observation = observe_signal_exit(&executable, name, signal);
            assert!(!observation.timed_out, "{executable:?} {name}");
            assert_eq!(
                observation.signal,
                Some(signal),
                "{executable:?} {name}: exit {:?}, stderr {}",
                observation.exit_code,
                String::from_utf8_lossy(&observation.stderr)
            );
            assert_eq!(observation.exit_code, None);
            assert!(observation.stdout.is_empty());
            assert!(observation.stderr.is_empty());
        }
    }
}
