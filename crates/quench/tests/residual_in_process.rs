//! End-to-end checks of in-process residual execution (`aot::residual::memory`).
use std::process::Command;

const CASES: &[(&str, &str, &str)] = &[
    ("arith", "console.log(1 + 2 * 3);\n", "7\n"),
    (
        "globals",
        "let g = 10; function inc(n) { g += n; } inc(5); inc(7); console.log(g);\n",
        "22\n",
    ),
    (
        "gc_loop",
        "let sum = 0; for (let i = 0; i < 50000; i++) { let o = { x: i, y: i + 1 }; sum += o.y - o.x; } console.log(sum);\n",
        "50000\n",
    ),
    (
        "try_throw",
        "try { throw new Error('boom'); } catch (e) { console.log(e.name + ':' + e.message); }\n",
        "Error:boom\n",
    ),
    (
        "null_fault",
        "function f(cond) { let o = cond ? { x: 42 } : null; return o.x; }\ntry { console.log(f(true)); console.log(f(false)); } catch (e) { console.log(e.name); }\n",
        "42\nTypeError\n",
    ),
];

#[test]
fn in_process_residual_handles_globals_gc_throws_and_null_faults() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("quench-res-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    for (name, source, expected) in CASES {
        let script = dir.join(format!("{name}.js"));
        std::fs::write(&script, source).expect("write script");
        let output = Command::new(env!("CARGO_BIN_EXE_quench"))
            .arg(&script)
            .env_remove("NODE_OPTIONS")
            .output()
            .expect("run quench");
        assert!(
            output.status.success(),
            "{name}: status {:?} stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), *expected, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
