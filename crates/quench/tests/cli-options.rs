use std::process::Command;

const SOURCE: &str = include_str!("fixtures/internal-options.cjs");

#[test]
fn gc_startup_options_match_node_at_environment_and_invocation_edges() {
    let source = "const d = Object.getOwnPropertyDescriptor(globalThis, 'gc'); console.log(JSON.stringify([typeof gc, d && [d.writable, d.enumerable, d.configurable, d.value === gc], require('internal/options').getOptionValue('--expose-gc')]));";
    for (environment, arguments) in [
        ("", vec![]),
        ("--expose-gc", vec![]),
        ("--expose_gc", vec![]),
        ("--expose-gc", vec!["--no-expose-gc"]),
        ("--expose-gc", vec!["--noexpose_gc"]),
        ("--no-expose-gc", vec!["--expose_gc"]),
        ("", vec!["--expose-gc", "--no_expose_gc"]),
        ("", vec!["--no-expose_gc", "--expose_gc"]),
    ] {
        let expected = Command::new("node")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("NODE_OPTIONS", environment)
            .arg("--expose-internals")
            .args(&arguments)
            .args(["-e", source])
            .output()
            .unwrap();
        assert!(
            expected.status.success(),
            "{environment} {arguments:?}: {}",
            String::from_utf8_lossy(&expected.stderr)
        );
        assert_gc_modes_match(environment, arguments, source, &expected);
    }
}

fn assert_gc_modes_match(
    environment: &str,
    arguments: Vec<&str>,
    source: &str,
    expected: &std::process::Output,
) {
    use std::process::Command;
    for mode in [Some("--no-jit"), None] {
        let actual = Command::new(env!("CARGO_BIN_EXE_quench"))
            .env_clear()
            .env("NODE_OPTIONS", environment)
            .args(mode)
            .arg("--expose-internals")
            .args(&arguments)
            .args(["-e", source])
            .output()
            .unwrap();
        assert_eq!(
            actual.status.code(),
            expected.status.code(),
            "{mode:?}: {}",
            String::from_utf8_lossy(&actual.stderr)
        );
        assert_eq!(
            actual.stdout, expected.stdout,
            "{mode:?} {environment} {arguments:?}"
        );
        assert_eq!(actual.stderr, expected.stderr);
    }
}

#[test]
fn internal_options_matches_node_in_interpreter_and_jit() {
    for arguments in [
        vec![],
        vec![
            "--no-warnings",
            "--conditions=one",
            "--conditions=two",
            "--report-directory=chosen",
            "--report-compact",
            "--test-random-seed=7",
        ],
    ] {
        let expected = Command::new("node")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .args(["--expose-internals"])
            .args(&arguments)
            .args(["-e", SOURCE])
            .output()
            .unwrap();
        assert!(
            expected.status.success(),
            "Node {}: {}",
            expected.status,
            String::from_utf8_lossy(&expected.stderr)
        );
        for mode in [Some("--no-jit"), None] {
            assert_quench_matches_node(&arguments, mode, &expected);
        }
    }
}

/// Runs quench in `mode` with `arguments` and checks its values and stderr against Node's
/// `expected` run of the same arguments.
fn assert_quench_matches_node(
    arguments: &[&str],
    mode: Option<&str>,
    expected: &std::process::Output,
) {
    let actual = Command::new(env!("CARGO_BIN_EXE_quench"))
        .env_clear()
        .args(mode)
        .arg("--expose-internals")
        .args(arguments)
        .args(["-e", SOURCE])
        .output()
        .unwrap();
    assert!(
        actual.status.success(),
        "{mode:?}: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    let actual_value: serde_json::Value = serde_json::from_slice(&actual.stdout).unwrap();
    let expected_value: serde_json::Value = serde_json::from_slice(&expected.stdout).unwrap();
    for (key, value) in expected_value.as_object().unwrap() {
        assert_eq!(&actual_value[key], value, "{mode:?} {arguments:?} {key}");
    }
    assert_eq!(actual.stderr, expected.stderr);
}

#[test]
fn internal_options_visibility_matches_node() {
    let source = "for (const name of ['internal/options', 'node:internal/options']) { try { require(name); console.log('loaded'); } catch (e) { console.log(e.code); } }";
    for arguments in [vec![], vec!["--expose-internals"]] {
        let expected = Command::new("node")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .args(&arguments)
            .args(["-e", source])
            .output()
            .unwrap();
        let actual = Command::new(env!("CARGO_BIN_EXE_quench"))
            .env_clear()
            .args(&arguments)
            .args(["-e", source])
            .output()
            .unwrap();
        assert!(actual.status.success());
        assert_eq!(actual.stdout, expected.stdout);
        assert_eq!(actual.stderr, expected.stderr);
    }
}

#[test]
fn internal_options_esm_exports_match_node() {
    let source = "import options, * as exports from 'internal/options'; import other from 'node:internal/options'; console.log(JSON.stringify([options === other, Object.keys(exports), exports.getOptionValue === undefined, options.getOptionValue('--warnings')]));";
    let expected = Command::new("node")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .args(["--expose-internals", "--input-type=module", "-e", source])
        .output()
        .unwrap();
    let actual = Command::new(env!("CARGO_BIN_EXE_quench"))
        .env_clear()
        .args(["--expose-internals", "--input-type=module", "-e", source])
        .output()
        .unwrap();
    assert!(
        expected.status.success(),
        "{}",
        String::from_utf8_lossy(&expected.stderr)
    );
    assert!(
        actual.status.success(),
        "{}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(actual.stdout, expected.stdout);
    assert_eq!(actual.stderr, expected.stderr);
}

#[test]
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn startup_preserves_user_allocator_environment() {
    let settings = "glibc.malloc.tcache_count=0:glibc.malloc.top_pad=0";
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .env_remove("NODE_OPTIONS")
        .env("GLIBC_TUNABLES", settings)
        .env("QUENCH_THREAD_CACHE_LIMITED", "1")
        .args([
            "--no-jit",
            "-e",
            "console.log(process.env.GLIBC_TUNABLES, process.env.QUENCH_THREAD_CACHE_LIMITED)",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), format!("{settings} 1\n"));
}
