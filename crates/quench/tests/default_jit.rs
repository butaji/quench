//! `quench` runs compiled code by default; `--no-jit` alone selects the interpreter.
use std::process::Command;

const HOT_LOOP: &str = "function f(n){let s=0;for(let i=0;i<n;i++)s=(s+i)|0;return s} for(let k=0;k<200;k++)f(100000);";

/// Missing counters are not evidence that a tier stayed idle.
fn traced(command: &mut Command) -> (Vec<u8>, String) {
    let output = command
        .env("QUENCH_TRACE", "js-jit")
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench");
    let trace = String::from_utf8(output.stderr).expect("UTF-8 trace");
    assert!(output.status.success(), "{command:?} failed\n{trace}");
    assert!(
        trace
            .lines()
            .any(|line| line.starts_with("QUENCH_TIER_EVENTS ")),
        "missing tier events for {command:?}\n{trace}"
    );
    (output.stdout, trace)
}

fn hot_trace(arguments: &[&str]) -> String {
    traced(
        Command::new(env!("CARGO_BIN_EXE_quench"))
            .args(arguments)
            .args(["-e", HOT_LOOP]),
    )
    .1
}

/// Loop sites holding compiled code, as the hot loop's statistics report them.
fn compiles(arguments: &[&str]) -> u64 {
    hot_trace(arguments)
        .lines()
        .filter_map(|line| line.strip_prefix("QUENCH_JS_JIT_STATS "))
        .map(|json| count_after(json, "\"currently_compiled_sites\":"))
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
    let (ok, stderr) = run_flags(&["--q-jit"]);
    assert!(!ok && stderr.contains("unknown JIT flag --q-jit"));
    assert!(
        compiles(&["--u-jit"]) > 0,
        "--u-jit: the hot loop runs compiled code"
    );
}

/// Runs the fixture under `flag`; the exit status and stdout.
fn run_fixture<'a>(flag: impl Into<Option<&'a str>>, fixture: &str) -> (bool, String) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture);
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(flag.into())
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
    for fixture in ["base_jit_webs.js", "base_jit_exit_state.js", "base_jit_equality.js"] {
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
    let (mut attempts, mut runs) = (0, 0);
    for json in hot_trace(&[flag])
        .lines()
        .filter_map(|line| line.strip_prefix("QUENCH_JS_JIT_STATS "))
    {
        let (function, osr) = json.split_once("\"osr\"").unwrap_or((json, ""));
        attempts += count_after(function, "\"compile_attempts\":");
        runs += count_after(osr, "\"runs\":");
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

/// Only count events from this run, including stores that report separately.
fn fixture_events(flag: Option<&str>, fixture: &str) -> (Vec<u8>, [u64; 5]) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture);
    let (stdout, trace) = traced(
        Command::new(env!("CARGO_BIN_EXE_quench"))
            .args(flag)
            .arg(path),
    );
    let mut counts = [0; 5];
    let keys = [
        "published",
        "entered",
        "osr_entered",
        "osr_left",
        "completed",
    ];
    for json in trace
        .lines()
        .filter_map(|line| line.strip_prefix("QUENCH_TIER_EVENTS "))
    {
        for (count, key) in counts.iter_mut().zip(keys) {
            *count += count_after(json, &format!("\"{key}\":"));
        }
    }
    (stdout, counts)
}

/// Stencil regions and published function bodies must preserve the interpreter's
/// output across native exits. A closed image is ineligible for this open program.
#[test]
fn osr_transitions_between_tiers_keep_the_output() {
    let (expected, interpreted) = fixture_events(Some("--no-jit"), "osr_transitions.js");
    assert_eq!(expected.iter().filter(|&&byte| byte == b'\n').count(), 6);
    assert_eq!(interpreted, [0; 5], "no native code under --no-jit");
    for flag in ["--b-jit", "--u-jit", "--"] {
        let (actual, events) = fixture_events(Some(flag), "osr_transitions.js");
        assert_eq!(actual, expected, "osr_transitions.js under {flag}");
        if cfg!(target_arch = "x86_64") {
            let [published, entered, regions, exits, _] = events;
            assert!(
                published > 0 && entered > 0,
                "{flag} body events {events:?}"
            );
            assert!(regions > 0 && exits > 0, "{flag} region events {events:?}");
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
            [
                "left a",
                "left a",
                "right ab",
                "right abc",
                "left abc",
                "5000"
            ],
            "{flag}"
        );
    }
}

#[test]
fn host_functions_and_resolvers_keep_independent_descriptors() {
    for flag in ["--no-jit", "--b-jit", "--u-jit", "--"] {
        let (ok, stdout) = run_fixture(flag, "native_info.cjs");
        assert!(ok, "native_info.cjs under {flag}");
        assert_eq!(
            stdout.lines().collect::<Vec<_>>(),
            ["replaced false 4", "42"],
            "{flag}"
        );
    }
}

#[test]
#[cfg(all(feature = "jit", target_arch = "x86_64"))]
fn lua_hot_calls_complete_natively_in_compiled_modes() {
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let (stdout, events) = fixture_events(flag, "hot_calls.lua");
        assert_eq!(stdout, b"209924915070000\n", "{flag:?}");
        if flag == Some("--no-jit") {
            assert_eq!(events, [0; 5]);
        } else {
            let [_, entered, _, _, completed] = events;
            assert!(entered >= completed && completed > 0, "{flag:?} {events:?}");
        }
    }
}

/// The only loop uses both Lua value-equality operators. A numeric run
/// may specialize them, but later calls still distinguish zero from false.
#[test]
#[cfg(all(feature = "jit", target_arch = "x86_64"))]
fn lua_numeric_value_equality_runs_in_a_region_and_recovers() {
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let (stdout, events) = fixture_events(flag, "numeric_value_equality.lua");
        assert_eq!(
            stdout,
            b"true\tfalse\ntrue\tfalse\tfalse\nfalse\ttrue\ttrue\ttrue\n",
            "{flag:?}"
        );
        if matches!(flag, None | Some("--b-jit")) {
            assert!(events[2] > 0, "{flag:?} {events:?}");
        }
    }
}

/// Two frameless readers at the same PC depend on the parent's missing fields.
#[test]
fn prototype_writes_retire_both_leaf_readers() {
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let (ok, output) = run_fixture(flag, "leaf_readers.lua");
        assert!(ok, "{flag:?}");
        assert_eq!(output, "99\t42\n", "{flag:?}");
    }
}

/// An own-slot hint must recheck the layout, receiver and absence on each hop.
#[test]
fn own_link_reads_recheck_after_layout_and_presence_changes() {
    for flag in [
        None,
        Some("--no-jit"),
        Some("--b-jit"),
        Some("--u-jit"),
        Some("--compile=inline"),
        Some("--compile=background"),
    ] {
        let (ok, output) = run_fixture(flag, "own_link.lua");
        assert!(ok, "{flag:?}");
        assert_eq!(output, "true\t2\ntrue\t3\ntrue\t1\ntrue\n", "{flag:?}");
    }
}

/// Replacing a table-valued __index invalidates cached named reads for all receivers.
#[test]
fn named_index_replacement_updates_warm_and_new_sites() {
    for flag in [Some("--no-jit"), None, Some("--b-jit"), Some("--u-jit")] {
        let (ok, output) = run_fixture(flag, "named_index_replace.lua");
        assert!(ok, "{flag:?}");
        assert_eq!(
            output,
            "41\t7\n42\t42\t42\t42\t7\n9\t9\t43\t43\t7\ntrue\ttrue\t9\t7\n",
            "{flag:?}"
        );
        let (ok, output) = run_fixture(flag, "named_index_remove.lua");
        assert!(ok, "{flag:?}");
        assert_eq!(output, "true\ttrue\n", "{flag:?}");
    }
}

#[test]
fn operator_steps_resume_after_guest_conversion_and_throw() {
    let cases = [
        (
            "operator_resume.js",
            "25005000 4294967296 true\nstop/17 LR\n46 LRL 18\n",
        ),
        (
            "operator_resume.lua",
            "25005000\t4294967296\t0\nfalse\t8\t2\t18\n",
        ),
    ];
    for (fixture, expected) in cases {
        for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
            let (ok, output) = run_fixture(flag, fixture);
            assert!(ok, "{fixture} {flag:?}");
            assert_eq!(output, expected, "{fixture} {flag:?}");
        }
    }
}

#[test]
#[cfg(all(feature = "jit", target_arch = "x86_64"))]
fn recursive_side_effects_survive_an_unproductive_entry_trial() {
    let (expected, _) = fixture_events(Some("--no-jit"), "recursive_visits.lua");
    assert_eq!(expected, b"60000\t80000\n");
    let (actual, [_, entered, _, _, completed]) = fixture_events(None, "recursive_visits.lua");
    assert_eq!(actual, expected);
    // If the projection learns this branch, native completions also satisfy the law.
    // A body that never completes must stop retrying before every outer call pays for it.
    assert!(completed > 0 || entered < 20_000, "{entered} fruitless entries");
}

/// A counted loop must advance the whole window, even if its first
/// iteration would give the same predicate result as every later one.
#[test]
fn truth_rule_survives_counted_loop_iterations() {
    for flag in [Some("--no-jit"), None, Some("--b-jit"), Some("--u-jit")] {
        let (actual, _) = fixture_events(flag, "branch_truth.lua");
        assert_eq!(actual, b"2200000\n", "{flag:?}");
    }
}

/// Recursion drives native entry independently of numeric loop admission.
/// Exercise both branch polarities and materialized negation on each call.
#[test]
fn truth_rule_survives_native_recursion() {
    let (expected, _) = fixture_events(Some("--no-jit"), "recursive_truth.lua");
    assert_eq!(expected, b"2200000\n");
    for flag in [None, Some("--b-jit"), Some("--u-jit")] {
        let (actual, [_, entered, _, _, completed]) = fixture_events(flag, "recursive_truth.lua");
        assert_eq!(actual, expected, "{flag:?}");
        assert!(entered >= completed && completed > 0, "{flag:?} {entered} {completed}");
    }
}

/// A cached link must observe replacement, deletion, every __index effect
/// and a change of receiver shape, even with indexed storage on both nodes.
#[test]
fn field_chain_observes_mutation_and_absence() {
    for flag in [Some("--no-jit"), None, Some("--b-jit"), Some("--u-jit")] {
        let (actual, _) = fixture_events(flag, "field_chain.lua");
        assert_eq!(actual, b"60000\n100000\n140000\n20000\n220000\n", "{flag:?}");
    }
}

/// The final expression supplies zero, one nil, several aliased values, or
/// enough arguments to exceed the inline window. The callee mutates its alias.
#[test]
fn trailing_arguments_preserve_count_order_and_identity() {
    for flag in [Some("--no-jit"), None, Some("--b-jit"), Some("--u-jit")] {
        let (actual, _) = fixture_events(flag, "trailing_arguments.lua");
        assert_eq!(actual, b"513500\t1000\n", "{flag:?}");
        let (actual, _) = fixture_events(flag, "return_window.lua");
        assert_eq!(actual, b"16000\t8001\tfalse\t1\n", "{flag:?}");
    }
}

#[test]
fn property_plans_follow_receiver_and_descriptor_changes() {
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let (ok, output) = run_fixture(flag, "property_plans.js");
        assert!(ok, "{flag:?}");
        assert_eq!(output, "380000 11 16 2 1\n", "{flag:?}");
    }
}

#[test]
fn read_call_replaces_the_previous_return_count() {
    let (actual, _) = fixture_events(None, "read_return_count.lua");
    assert_eq!(actual, b"1\t42\n1\t43\n");
}

/// A dense index must be proved before narrowing the key. For example,
/// the low word of 2.5 is zero but it names a different property.
#[test]
fn dense_reads_keep_the_full_key_across_origin_and_tag_changes() {
    for (fixture, expected) in [
        ("tagged_index.lua", "2500000\n1250000\n"),
        ("tagged_index.js", "2500000\n1650000\n"),
    ] {
        for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
            let (ok, output) = run_fixture(flag, fixture);
            assert!(ok, "{fixture} {flag:?} {output}");
            assert_eq!(output, expected, "{fixture} {flag:?}");
        }
    }
}

/// Only a read into its own base register may reuse the receiver index.
/// Changing the layout and then invoking a getter must preserve both destinations.
#[test]
fn field_read_preserves_distinct_and_replacing_destinations() {
    let source = r#"
        let calls = 0;
        function check(a, b, expected) {
            const saved = b;
            a = a.next;
            const other = b.next;
            if (a !== expected || other !== expected || b !== saved) throw Error("field result");
        }
        const target = { value: 42 };
        const packed = { next: target };
        const wide = { a: 1, b: 2, c: 3, next: target };
        const getter = { get next() { calls++; return target; } };
        for (const o of [packed, wide, getter, packed]) {
            for (let i = 0; i < 1000; i++) check(o, o, target);
        }
        console.log(calls);
    "#;
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let (out, _) = traced(Command::new(env!("CARGO_BIN_EXE_quench")).args(flag).args(["-e", source]));
        assert_eq!(out, b"2000\n", "{flag:?}");
    }
}

/// Strict identity reads a single word in both the loop and its inlined callee.
/// The callee's constant pool is independent of its caller's register window.
#[test]
fn strict_nullish_tests_survive_call_composition() {
    for flag in [Some("--no-jit"), None, Some("--b-jit"), Some("--u-jit")] {
        let (out, [_, _, regions, _, _]) = fixture_events(flag, "strict_nullish.js");
        assert_eq!(out, b"340000 200000 560000 560000 560000 560000 560000\n", "{flag:?}");
        if cfg!(target_arch = "x86_64") && flag == Some("--b-jit") {
            assert!(regions > 0, "the strict comparisons must admit the loop");
        }
    }
}

#[test]
fn loop_reads_follow_the_current_activations_captured_binding() {
    for flag in [Some("--no-jit"), None, Some("--b-jit"), Some("--u-jit")] {
        let (out, [_, _, regions, _, _]) = fixture_events(flag, "window_reads.js");
        assert_eq!(out, b"32421120\n", "{flag:?}");
        if cfg!(target_arch = "x86_64") && flag == Some("--b-jit") {
            assert!(regions > 0, "the loop must admit captured reads");
        }
    }
}

/// A leave before the first backedge must preserve work preceding the
/// method read. Repeated misses should cost less than one retry per call.
#[test]
#[cfg(all(feature = "jit", target_arch = "x86_64"))]
fn unproductive_loop_entries_back_off_without_replaying_the_prefix() {
    let (expected, _) = fixture_events(Some("--no-jit"), "loop_retry.lua");
    assert_eq!(expected, b"120180000\n");
    for flag in [None, Some("--b-jit")] {
        let (actual, [_, _, completed, exits, _]) = fixture_events(flag, "loop_retry.lua");
        assert_eq!(actual, expected);
        assert!(completed > 0 || exits < 60, "{flag:?} {exits} fruitless exits");
    }
}

/// A known initial layout says nothing about the lifetime of a method.
/// Replacing and deleting it through an alias must affect the next run.
#[test]
fn named_first_write_keeps_method_calls_and_sequence_updates_live() {
    for flag in [Some("--no-jit"), None, Some("--b-jit"), Some("--u-jit")] {
        let (out, [_, _, regions, _, _]) = fixture_events(flag, "method_record.lua");
        assert_eq!(out, b"120060000\n240120000\n360180000\n2\tzero\tone\t17\ttwo\n", "{flag:?}");
        if cfg!(all(feature = "jit", target_arch = "x86_64")) && flag.is_none() {
            assert!(regions > 0, "a named first write should admit the method loop");
        }
    }
}

/// The long run exhausts multiple region budgets. New activations then
/// finish at and just past a budget boundary without replaying a step.
#[test]
#[cfg(all(feature = "jit", target_arch = "x86_64"))]
fn region_budget_exits_preserve_completed_iterations() {
    for (fixture, expected) in [
        ("region_budget.lua", "3500001\t1048576\t1048577\n"),
        ("region_budget.js", "3500001 1048576 1048577\n"),
    ] {
        for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
            let (output, events) = fixture_events(flag, fixture);
            assert_eq!(output, expected.as_bytes(), "{fixture} {flag:?}");
            if flag == Some("--b-jit") {
                let [_, _, entered, left, _] = events;
                assert!(entered > 0 && left > 0, "{fixture} {events:?}");
            }
        }
    }
}

/// Reuse the same indexed reads across a change of encoding and a hole.
/// One-based doubles keep their float subtype, and both origins preserve negative zero.
#[test]
fn dense_reads_follow_the_current_encoding() {
    for fixture in ["dense_encoding.lua", "dense_encoding.js"] {
        for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
            let (output, _) = fixture_events(flag, fixture);
            assert_eq!(output, b"30000\n30000\n30000\n", "{fixture} {flag:?}");
        }
    }
}

/// Both arrays are live at the loop header. One-based storage must not
/// turn the entry's wide run into an empty view at every indexed read.
#[test]
fn dense_entry_reads_keep_the_logical_origin() {
    for fixture in ["entry_origin.lua", "entry_origin.js"] {
        for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
            let (output, [_, _, entered, _, _]) = fixture_events(flag, fixture);
            assert_eq!(output, b"500000\n", "{fixture} {flag:?}");
            if cfg!(all(feature = "jit", target_arch = "x86_64")) && flag.is_none() {
                assert!(entered > 0, "{fixture} never ran the indexed loop");
            }
        }
    }
}

/// Each entry observes its current local, including a change to a proxy or
/// indexed object. A call inside the loop may also rebind the captured slot.
#[test]
fn indexed_locals_follow_rebinding_between_and_within_runs() {
    for fixture in ["local_views.lua", "local_views.js"] {
        for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
            let (output, _) = fixture_events(flag, fixture);
            let text = std::str::from_utf8(&output).unwrap();
            assert_eq!(
                text.split_whitespace().collect::<Vec<_>>(),
                ["117000", "51000", "186000", "105000"],
                "{fixture} {flag:?}"
            );
        }
    }
}

/// Length and indexed reads must agree about which array is in the local.
#[test]
fn indexed_locals_observe_length_changes_and_accessors() {
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let (output, _) = fixture_events(flag, "local_length.js");
        assert_eq!(output, b"20520\n12800\n12940 20\n", "{flag:?}");
    }
}

/// A failed array entry must widen to a live read. Replaying the same
/// accessor must not keep rejecting the same entry proof.
#[cfg(all(feature = "jit", target_arch = "x86_64"))]
#[test]
fn failed_local_view_widens_once() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/local_length.js");
    let (output, trace) = traced(Command::new(env!("CARGO_BIN_EXE_quench")).arg(fixture));
    assert_eq!(output, b"20520\n12800\n12940 20\n");
    let loops = trace
        .lines()
        .find(|line| line.starts_with("bjit-loops "))
        .expect("missing loop statistics");
    assert!(count_after(loops, " compiles=") > 0, "{loops}");
    assert!(loops.contains(" declined=") && count_after(loops, " declined=") <= 1, "{loops}");
}

/// A merged return is boolean only when every incoming value is boolean.
/// Include an overwritten result and exercise both branch polarities.
#[test]
fn composed_returns_keep_their_truth_rule_at_joins() {
    for flag in [Some("--no-jit"), None, Some("--b-jit"), Some("--u-jit")] {
        for (fixture, expected) in [
            ("return_truth.js", b"650000\n".as_slice()),
            ("return_truth.lua", b"1050000\n".as_slice()),
        ] {
            let (actual, _) = fixture_events(flag, fixture);
            assert_eq!(actual, expected, "{fixture} {flag:?}");
        }
    }
}

/// The link's key stays fixed as a call overwrites the value through an alias.
/// Repeat with a distinct object that starts with the same keys.
#[test]
fn field_loads_follow_storage_changes_across_calls() {
    for fixture in ["link_storage.js", "link_storage.lua"] {
        for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
            let (output, _) = fixture_events(flag, fixture);
            assert_eq!(output, b"160000\n120000\n", "{fixture} {flag:?}");
        }
    }
}

#[test]
fn counted_advance_recovers_at_both_integer_limits() {
    let expected = b"100005\t2147483651\n100005\t-2147483652\n100001\t2147483647\n100001\t-2147483648\n0\t1\n1\t1\n";
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let (output, _) = fixture_events(flag, "count_boundaries.lua");
        assert_eq!(output, expected, "{flag:?}");
    }
}

/// Replay the receiver read on a bound index miss before calling the getter.
#[test]
fn indexed_local_miss_restores_the_current_receiver() {
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let (output, _) = fixture_events(flag, "local_index_recovery.js");
        assert_eq!(output, b"123180 20\n", "{flag:?}");
    }
}

/// Header integrity flags must never become bits of the property index.
#[test]
fn arena_reads_preserve_links_across_integrity_changes() {
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let (output, _) = fixture_events(flag, "arena_position.js");
        assert_eq!(output, b"400013\n400011\n400013\n400011\n400013\n", "{flag:?}");
    }
}
