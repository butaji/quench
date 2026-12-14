//! `quench` runs compiled code by default; `--no-jit` alone selects the interpreter.
use std::process::Command;

const HOT_LOOP: &str = "function f(n){let s=0;for(let i=0;i<n;i++)s=(s+i)|0;return s} for(let k=0;k<200;k++)f(100000);";

/// The compiles the run's JIT statistics report: function compiles and loop-region compiles.
fn compiles(arguments: &[&str]) -> u64 {
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(arguments)
        .args(["-e", HOT_LOOP])
        .env("QUENCH_TRACE", "js-jit")
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter_map(|line| line.strip_prefix("QUENCH_JS_JIT_STATS "))
        .map(|json| count_after(json, "\"compile_successes\":"))
        .sum()
}

fn count_after(json: &str, key: &str) -> u64 {
    json.split(key)
        .skip(1)
        .map(|rest| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse::<u64>()
                .unwrap_or(0)
        })
        .sum()
}

#[test]
fn a_hot_loop_compiles_by_default_and_not_under_no_jit() {
    assert!(
        compiles(&[]) > 0,
        "no flag: the hot loop must run compiled code"
    );
    assert_eq!(compiles(&["--no-jit"]), 0, "--no-jit: nothing compiles");
    assert_eq!(function_attempts_and_region_runs("--no-jit"), (0, 0));
}

/// Run `quench` with the flags and a trivial program; the exit status and stderr.
fn run_flags(arguments: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(arguments)
        .args(["-e", "1"])
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn the_jit_mode_flags_select_one_mode_and_the_old_flag_is_gone() {
    for flag in ["--no-jit", "--b-jit", "--u-jit"] {
        assert!(run_flags(&[flag]).0, "{flag} runs");
    }
    assert!(
        !run_flags(&["--no-jit", "--b-jit"]).0,
        "two modes are an error"
    );
    assert!(
        !run_flags(&["--b-jit", "--u-jit"]).0,
        "two modes are an error"
    );
    assert!(!run_flags(&["--jit"]).0, "--jit is removed");
    let (ok, stderr) = run_flags(&["--zz-jit"]);
    assert!(
        !ok && stderr.contains("unknown JIT flag --zz-jit"),
        "any other --*-jit flag is an unknown-flag error: {stderr}"
    );
    if cfg!(target_arch = "x86_64") {
        assert!(
            compiles(&["--b-jit"]) > 0,
            "--b-jit: the hot number loop runs from stencils"
        );
    }
    assert!(!run_flags(&["--q-jit"]).0, "--q-jit is removed");
    assert!(
        compiles(&["--u-jit"]) > 0,
        "--u-jit: the hot loop runs compiled code"
    );
}

/// Runs the fixture under `flag`; the exit status and stdout.
fn run_fixture(flag: &str, fixture: &str) -> (bool, String) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture);
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg(flag)
        .arg(path)
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

/// Loops whose registers hold ints, then doubles, then ints, left at every guard (widening
/// recompiles, element and tag exits) leave the lane exactly as the interpreter has it.
#[test]
fn b_jit_exits_leave_the_interpreters_state() {
    for fixture in ["base_jit_webs.js", "base_jit_exit_state.js"] {
        let expected = run_fixture("--no-jit", fixture);
        assert!(expected.0, "{fixture} under --no-jit");
        for _ in 0..3 {
            assert_eq!(
                run_fixture("--b-jit", fixture),
                expected,
                "{fixture} under --b-jit"
            );
        }
    }
}

/// The function-level compile attempts (before each function's `osr` section) and the loop-region runs of a run's statistics.
fn function_attempts_and_region_runs(flag: &str) -> (u64, u64) {
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args([flag, "-e", HOT_LOOP])
        .env("QUENCH_TRACE", "js-jit")
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (mut attempts, mut runs) = (0, 0);
    for json in String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter_map(|line| line.strip_prefix("QUENCH_JS_JIT_STATS "))
    {
        let (function, osr) = json.split_once("\"osr\"").unwrap_or((json, ""));
        attempts += count_after(function, "\"compile_attempts\":");
        runs += count_after(osr, "\"native_region_runs\":");
    }
    (attempts, runs)
}

#[test]
fn b_jit_compiles_no_function_and_runs_base_regions() {
    let (attempts, runs) = function_attempts_and_region_runs("--b-jit");
    assert_eq!(
        attempts, 0,
        "--b-jit: no Cranelift function compile is attempted"
    );
    // The stencil strip emits the x86-64 frame shapes; another host runs the lanes instead.
    if cfg!(target_arch = "x86_64") {
        assert!(runs > 0, "--b-jit: the hot loop runs its stencil region");
    }
}

/// Runs the fixture under `flag` with the JIT statistics on; the loop counters named by `keys`,
/// summed over the run's `osr` totals (before each record's per-site list).
fn fixture_osr_counts(flag: &str, fixture: &str, keys: [&str; 3]) -> [u64; 3] {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture);
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg(flag)
        .arg(path)
        .env("QUENCH_TRACE", "js-jit")
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench");
    let mut counts = [0; 3];
    for json in String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter_map(|line| line.strip_prefix("QUENCH_JS_JIT_STATS "))
    {
        let osr = json.split_once("\"osr\"").map_or("", |(_, osr)| osr);
        let totals = osr
            .split_once("\"sites\"")
            .map_or(osr, |(totals, _)| totals);
        for (count, key) in counts.iter_mut().zip(keys) {
            *count += count_after(totals, &format!("\"{key}\":"));
        }
    }
    counts
}

/// A hot loop that enters and leaves native regions must preserve the
/// interpreter's state. The closed projection runs before the engine starts.
#[test]
fn osr_transitions_between_tiers_keep_the_output() {
    let expected = run_fixture("--no-jit", "osr_transitions.js");
    assert!(
        expected.0 && expected.1.lines().count() == 6,
        "--no-jit: {}",
        expected.1
    );
    // `--` ends the options: the default mode, every tier on.
    for flag in ["--b-jit", "--u-jit", "--"] {
        assert_eq!(
            run_fixture(flag, "osr_transitions.js"),
            expected,
            "osr_transitions.js under {flag}"
        );
    }
    if cfg!(target_arch = "x86_64") {
        let keys = ["native_region_runs", "exits", "tier_ups"];
        for flag in ["--", "--u-jit", "--b-jit"] {
            let [runs, exits, published] = fixture_osr_counts(flag, "osr_transitions.js", keys);
            assert!(
                runs > exits && exits > 0,
                "{flag}: {runs} runs, {exits} exits"
            );
            assert_eq!(
                published, 0,
                "{flag}: only stencil regions run at backedges"
            );
        }
    }
}

#[test]
fn indexed_inputs_require_a_matching_view_on_every_entry() {
    for flag in ["--no-jit", "--b-jit", "--u-jit", "--"] {
        let (ok, stdout) = run_fixture(flag, "indexed_inputs.js");
        assert!(ok, "indexed_inputs.js under {flag}");
        assert_eq!(
            stdout.lines().collect::<Vec<_>>(),
            ["61440", "104448", "61440", "104448", "61440"],
            "{flag}"
        );
    }
}

#[test]
fn no_jit_never_enters_a_compiled_loop() {
    assert_eq!(function_attempts_and_region_runs("--no-jit"), (0, 0));
}

#[test]
fn shared_conditional_exits_preserve_javascript_truth_and_order() {
    for flag in ["--no-jit", "--b-jit", "--u-jit", "--"] {
        let (ok, stdout) = run_fixture(flag, "conditional_exits.js");
        assert!(ok, "conditional_exits.js under {flag}");
        assert_eq!(
            stdout.lines().collect::<Vec<_>>(),
            ["left a", "left a", "right ab", "right abc", "left abc", "5000"],
            "{flag}"
        );
    }
}

#[test]
fn host_functions_and_resolvers_keep_independent_descriptors() {
    for flag in ["--no-jit", "--b-jit", "--u-jit", "--"] {
        let (ok, stdout) = run_fixture(flag, "native_info.cjs");
        assert!(ok, "native_info.cjs under {flag}");
        assert_eq!(stdout.lines().collect::<Vec<_>>(), ["replaced false 4", "42"], "{flag}");
    }
}
