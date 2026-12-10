//! Starts each case process through `rss-exec`, enforces its deadline with a watchdog
//! thread, and turns every reaped process into a `Sample`.

use super::*;
use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

const WATCHDOG_INTERVAL: Duration = Duration::from_millis(50);
const STDERR_FILE_MODE: libc::mode_t = 0o600;
/// The line `rss-exec` ends its stderr with: `rss-exec maxrss_kib=N status=S`.
const RSS_EXEC_PREFIX: &str = "rss-exec maxrss_kib=";
/// Samples between the progress lines `measure` writes to stderr.
const PROGRESS_INTERVAL: usize = 1000;
/// The position of the report path in the quench worker command `quench --worker FILE REPORT`.
const WORKER_REPORT_ARGUMENT: usize = 3;

/// Starts `argv` with `posix_spawn`; stdin and stdout are `/dev/null`, stderr is `stderr`.  // AUDIT(TOD-2545 #50) open work order (do it, then delete this comment; never delete it unfixed): delete this spawn and call the quench-test262 bounded-process spawn primitive instead.
fn spawn(argv: &[String], environment: &[CString], stderr: &Path) -> Result<libc::pid_t, String> {
    let arguments = c_arguments(argv)?;
    let argv = null_terminated_pointers(&arguments);
    let envp = null_terminated_pointers(environment);
    let null = CString::new("/dev/null").unwrap();
    let stderr = CString::new(stderr.as_os_str().as_encoded_bytes())
        .map_err(|_| "stderr path contains NUL")?;
    // SAFETY: the file actions are initialized before use and destroyed after the spawn;
    // argv and envp are null-terminated arrays of C strings that outlive the call.
    unsafe {
        let mut actions: libc::posix_spawn_file_actions_t = std::mem::zeroed();
        libc::posix_spawn_file_actions_init(&mut actions);
        stdio_actions(&mut actions, &null, &stderr);
        let mut pid = 0;
        let spawned = libc::posix_spawn(
            &mut pid,
            arguments[0].as_ptr(),
            &actions,
            std::ptr::null(),
            argv.as_ptr(),
            envp.as_ptr(),
        );
        libc::posix_spawn_file_actions_destroy(&mut actions);
        if spawned != 0 {
            return Err(format!(
                "{}: {}",
                argv_name(&arguments),
                std::io::Error::from_raw_os_error(spawned)
            ));
        }
        Ok(pid)
    }
}

/// `argv` as C strings; an argument with a NUL byte is an error.
fn c_arguments(argv: &[String]) -> Result<Vec<CString>, String> {
    argv.iter()
        .map(|argument| {
            CString::new(argument.as_str()).map_err(|_| format!("{argument:?} contains NUL"))
        })
        .collect::<Result<Vec<_>, _>>()
}

/// The pointers of `strings`, then a null pointer, as `posix_spawn` takes them.
fn null_terminated_pointers(strings: &[CString]) -> Vec<*mut libc::c_char> {
    let mut pointers: Vec<*mut libc::c_char> = strings
        .iter()
        .map(|string| string.as_ptr().cast_mut())
        .collect();
    pointers.push(std::ptr::null_mut());
    pointers
}

/// Stdin and stdout go to `/dev/null`, and stderr to `stderr`, truncated.
fn stdio_actions(actions: &mut libc::posix_spawn_file_actions_t, null: &CString, stderr: &CString) {
    // SAFETY: `actions` is initialized, and each path outlives the call that copies it.
    unsafe {
        libc::posix_spawn_file_actions_addopen(
            actions,
            libc::STDIN_FILENO,
            null.as_ptr(),
            libc::O_RDONLY,
            0,
        );
        libc::posix_spawn_file_actions_addopen(
            actions,
            libc::STDOUT_FILENO,
            null.as_ptr(),
            libc::O_WRONLY,
            0,
        );
        libc::posix_spawn_file_actions_addopen(
            actions,
            libc::STDERR_FILENO,
            stderr.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
            STDERR_FILE_MODE,
        );
    }
}

fn argv_name(arguments: &[CString]) -> String {
    arguments[0].to_string_lossy().into_owned()
}

/// The thread that kills each registered child past its deadline, until `done` is set.
fn spawn_watchdog(
    watchdog: &Arc<Mutex<HashMap<i32, Instant>>>,
    done: &Arc<AtomicUsize>,
) -> thread::JoinHandle<()> {
    let watchdog = watchdog.clone();
    let done = done.clone();
    thread::spawn(move || {
        while done.load(Ordering::Relaxed) == 0 {
            thread::sleep(WATCHDOG_INTERVAL);
            let now = Instant::now();
            for (pid, deadline) in watchdog.lock().unwrap().iter() {
                if now > *deadline {
                    // SAFETY: the pid is unreaped while registered (`wait_measured`).
                    unsafe { libc::kill(*pid, libc::SIGKILL) };
                }
            }
        }
    })
}

pub(super) fn measure(options: &Options, cases: &[Case]) -> Result<Vec<Sample>, String> {
    let next = AtomicUsize::new(0);
    let per_round = cases.len() * ENGINES.len();
    let total = per_round * options.rounds;
    let samples = Mutex::new(Vec::with_capacity(total));
    let watchdog = Arc::new(Mutex::new(HashMap::<i32, Instant>::new()));
    let done = Arc::new(AtomicUsize::new(0));
    let watch = spawn_watchdog(&watchdog, &done);
    thread::scope(|scope| {
        for _ in 0..options.jobs {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= total {
                        break;
                    }
                    let round = index / per_round;
                    let (case, engine) = (index % per_round / ENGINES.len(), index % ENGINES.len());
                    let mut sample = run_one(options, &cases[case], case, engine, &watchdog);
                    sample.round = round;
                    let mut samples = samples.lock().unwrap();
                    samples.push(sample);
                    if samples.len() % PROGRESS_INTERVAL == 0 {
                        eprintln!("progress={}/{total}", samples.len());
                    }
                }
            });
        }
    });
    done.store(1, Ordering::Relaxed);
    watch.join().map_err(|_| "watchdog panicked")?;
    let mut samples = samples.into_inner().unwrap();
    samples.sort_by_key(|sample| (sample.case, sample.engine, sample.round));
    Ok(samples)
}

/// The maximum resident size the measuring wrapper reported in `stderr`, else `fallback`.
fn reported_maxrss(stderr: &Path, fallback: i64) -> i64 {
    fs::read_to_string(stderr)
        .ok()
        .and_then(|text| {
            text.lines().rev().find_map(|line| {
                line.strip_prefix(RSS_EXEC_PREFIX)?
                    .split_whitespace()
                    .next()?
                    .parse::<i64>()
                    .ok()
            })
        })
        .unwrap_or(fallback)
}

/// The `rss-exec` command line for `engine`'s case: the wrapper, `--`, then the case's command.
fn measured_argv(options: &Options, case: &Case, engine: usize) -> Vec<String> {
    let mut argv = vec![options.rss_exec.display().to_string(), "--".into()];
    argv.extend(case.commands[engine].iter().cloned());
    argv
}

fn run_one(
    options: &Options,
    case: &Case,
    index: usize,
    engine: usize,
    watchdog: &Mutex<HashMap<i32, Instant>>,
) -> Sample {
    let argv = measured_argv(options, case, engine);
    let environment = environment(engine, options);
    let stderr = options
        .out
        .join("scratch")
        .join(format!("{index}-{engine}.stderr"));
    let started = Instant::now();
    let measured = spawn(&argv, &environment, &stderr).map(|pid| {
        watchdog
            .lock()
            .unwrap()
            .insert(pid, started + options.timeout);
        wait_measured(pid, watchdog)
    });
    let wall_ms = started.elapsed().as_secs_f64() * MICROS_PER_MILLI;
    let (status, usage) = measured.unwrap_or_else(|_| (SIGNAL_STATUS_BASE, zeroed_usage()));
    let timed_out = wall_ms >= options.timeout.as_secs_f64() * MICROS_PER_MILLI;
    let status = if timed_out { TIMEOUT_STATUS } else { status };
    let passed = status == 0 && outcome_passed(options, case, engine);
    let maxrss_kib = reported_maxrss(&stderr, usage.ru_maxrss);
    let _ = fs::remove_file(&stderr);
    Sample {
        round: 0,
        case: index,
        engine,
        wall_ms,
        user_ms: timeval_ms(usage.ru_utime),
        sys_ms: timeval_ms(usage.ru_stime),
        maxrss_kib,
        status,
        passed,
    }
}

/// A Quench Wasm worker exits 0 after scoring; its report (one outcome per directive)
/// says whether every directive passed. The others' exit status is their verdict.
fn outcome_passed(options: &Options, case: &Case, engine: usize) -> bool {
    if options.suite != Suite::Wasm || ENGINES[engine] != "quench" {
        return true;
    }
    let report = PathBuf::from(&case.commands[engine][WORKER_REPORT_ARGUMENT]);
    let passed = fs::read_to_string(&report)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|report| report.as_array().cloned())
        .is_some_and(|outcomes| outcomes.iter().all(|outcome| outcome["outcome"] == "pass"));
    let _ = fs::remove_file(&report);
    passed
}

fn zeroed_usage() -> libc::rusage {
    // SAFETY: rusage is plain integers; all-zero is a valid value.
    unsafe { std::mem::zeroed() }
}

fn timeval_ms(time: libc::timeval) -> f64 {
    time.tv_sec as f64 * MICROS_PER_MILLI + time.tv_usec as f64 / MICROS_PER_MILLI
}

/// Waits for `pid` without reaping it, takes it off the watchdog, then reaps it with its
/// resource usage, so the watchdog never signals a reused pid.
fn wait_measured(pid: i32, watchdog: &Mutex<HashMap<i32, Instant>>) -> (i32, libc::rusage) {
    // SAFETY: siginfo is plain data; waitid fills it.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: pid names this process's child; WNOWAIT leaves it reapable.
    unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOWAIT,
        )
    };
    watchdog.lock().unwrap().remove(&pid);
    let mut status = 0;
    let mut usage = zeroed_usage();
    // SAFETY: reaps the exited child and writes its status and usage to live values.
    unsafe { libc::wait4(pid, &mut status, 0, &mut usage) };
    let code = if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else {
        SIGNAL_STATUS_BASE + libc::WTERMSIG(status)
    };
    (code, usage)
}
