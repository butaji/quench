//! The standalone residual's primitive contract: P0 hello, P1 int loop, P2 struct fields, each
//! compiled to a native binary and compared with its C -O2 twin's exact output.

use std::path::Path;
use std::process::Command;

/// P0: one constant print.
const P0: &str = "console.log(1);\n";
/// P1: a fused int loop.
const P1: &str = "var sum = 0;\nvar i = 0;\nwhile (i < 20000000) {\n  sum = (sum + (i ^ 0x5bd1e995)) | 0;\n  sum = (sum ^ (sum >>> 13)) | 0;\n  sum = (sum + (i << 7)) | 0;\n  i = i + 1;\n}\nconsole.log(sum);\n";
/// P2: a linked list of fixed-layout objects through an arena scope.
const P2: &str = "function Node(next, val) {\n  this.next = next;\n  this.val = val | 0;\n}\nfunction run() {\n  var head = null;\n  var i = 7;\n  while (i >= 0) {\n    head = new Node(head, i * 3 + 1);\n    i = i - 1;\n  }\n  var sum = 0;\n  var p = head;\n  while (p != null) {\n    sum = (sum + p.val) | 0;\n    p.val = (p.val + 1) | 0;\n    p = p.next;\n  }\n  return sum;\n}\nvar total = 0;\nvar n = 0;\nwhile (n < 200000) {\n  total = (total + run()) | 0;\n  n = n + 1;\n}\nconsole.log(total);\n";

fn compile(name: &str, source: &str, out: &Path) -> Result<quench_runtime_engine::residual::StandaloneReport, String> {
    let program = quench_runtime::Engine::specialize(source, name).unwrap();
    let facts = quench_runtime::compile::aot_facts::analyze(&program);
    quench_runtime_engine::residual::try_compile_standalone(&program, &facts, out).map_err(|error| error.to_string())
}

fn run(path: &Path) -> (String, i32) {
    let output = Command::new(path).output().expect("the standalone binary runs");
    (String::from_utf8_lossy(&output.stdout).into_owned(), output.status.code().unwrap_or(-1))
}

fn assert_primitive(name: &str, source: &str, expected: &str) -> quench_runtime_engine::residual::StandaloneReport {
    let out = std::env::temp_dir().join(format!("quench-residual-{name}"));
    let report = compile(name, source, &out).expect("the primitive compiles standalone");
    let (stdout, status) = run(&out);
    assert_eq!((stdout.as_str(), status), (expected, 0), "{report:?}");
    assert!(report.binary_bytes <= 34 * 1024, "{report:?}");
    report
}

#[test]
fn p0_hello() {
    let report = assert_primitive("p0", P0, "1\n");
    eprintln!("p0 bytes {}", report.binary_bytes);
}

#[test]
fn p1_int_loop() {
    let report = assert_primitive("p1", P1, "614553640\n");
    eprintln!("p1 bytes {}", report.binary_bytes);
}

#[test]
fn p2_struct_fields() {
    let report = assert_primitive("p2", P2, "18400000\n");
    eprintln!("p2 bytes {} scoped {}", report.binary_bytes, report.scoped_functions);
}

#[test]
fn test_residual_inline_object_branch() {
    let source = "function Task(state) { this.state = state; }\nTask.prototype.isSuspended = function () { if (this.state === 2) { return 10; } return 20; };\nvar t1 = new Task(2); var t2 = new Task(1); console.log(t1.isSuspended() + t2.isSuspended());\n";
    let out = std::env::temp_dir().join("quench-residual-object-branch");
    let report = compile("object-branch.js", source, &out).expect("object branch compiles");
    let (stdout, status) = run(&out);
    assert_eq!((stdout.as_str(), status), ("30\n", 0), "{report:?}");
}

#[test]
fn test_residual_inline_captured_global_branch() {
    let source = "var STATE_SUSPENDED = 2;\nfunction Task(state) { this.state = state; }\nTask.prototype.isSuspended = function () { if (this.state === STATE_SUSPENDED) { return 10; } return 20; };\nvar t1 = new Task(2); var t2 = new Task(1); console.log(t1.isSuspended() + t2.isSuspended());\n";
    let out = std::env::temp_dir().join("quench-residual-captured-branch");
    let report = compile("captured-branch.js", source, &out).expect("captured branch compiles");
    let (stdout, status) = run(&out);
    assert_eq!((stdout.as_str(), status), ("30\n", 0), "{report:?}");
}

#[test]
fn test_residual_is_held_or_suspended() {
    let source = "var STATE_HELD = 4;\nvar STATE_SUSPENDED = 2;\nfunction TCB(state) { this.state = state; }\nTCB.prototype.isHeldOrSuspended = function () { return (this.state & STATE_HELD) != 0 || (this.state == STATE_SUSPENDED); };\nvar t1 = new TCB(4); var t2 = new TCB(2); var t3 = new TCB(1);\nvar r1 = t1.isHeldOrSuspended() ? 10 : 0; var r2 = t2.isHeldOrSuspended() ? 20 : 0; var r3 = t3.isHeldOrSuspended() ? 40 : 0;\nconsole.log(r1 + r2 + r3);\n";
    let out = std::env::temp_dir().join("quench-residual-held");
    let report = compile("held.js", source, &out).expect("held compiles");
    let (stdout, status) = run(&out);
    assert_eq!((stdout.as_str(), status), ("30\n", 0), "{report:?}");
}

#[test]
fn richards_core_runs_standalone() {
    let richards = std::fs::read_to_string("../../quench-bench/js-engine-benchmark/v8-v7/richards.js").unwrap();
    let source = format!("function BenchmarkSuite(name, reference, benchmarks) {{ this.name = name; this.reference = reference; this.benchmarks = benchmarks; }}\nfunction Benchmark(name, run) {{ this.name = name; this.run = run; }}\n{richards}\nfor (var i = 0; i < 2000; i++) runRichards();\nconsole.log(\"ok\");\n");
    let out = std::env::temp_dir().join("quench-residual-richards-core");
    let report = compile("richards-core.js", &source, &out).expect("core richards compiles standalone");
    let (stdout, status) = run(&out);
    assert_eq!((stdout.as_str(), status), ("ok\n", 0), "{report:?}");
    eprintln!("richards core bytes {}", report.binary_bytes);
}

#[test]
fn richards_falls_back_cleanly() {    let base = std::fs::read_to_string("../../quench-bench/js-engine-benchmark/v8-v7/base.js").unwrap();
    let richards = std::fs::read_to_string("../../quench-bench/js-engine-benchmark/v8-v7/richards.js").unwrap();
    let program = quench_runtime::Engine::specialize(&format!("{base}\n{richards}"), "richards.js").unwrap();
    let facts = quench_runtime::compile::aot_facts::analyze(&program);
    let out = std::env::temp_dir().join("quench-residual-richards");
    match quench_runtime_engine::residual::try_compile_standalone(&program, &facts, &out) {
        Ok(_) => panic!("richards is not inside the P0-P2 standalone subset yet"),
        Err(reason) => eprintln!("richards falls back: {reason}"),
    }
}

/// A dynamic host value (the clock) has no standalone edge row: printing it must fall back to the
/// runtime image instead of lowering the call as a print and leaving the value undefined.
#[test]
fn dynamic_host_value_falls_back() {
    let program = quench_runtime::Engine::specialize("console.log(Date.now());", "date-now.js").unwrap();
    let facts = quench_runtime::compile::aot_facts::analyze(&program);
    let out = std::env::temp_dir().join("quench-residual-date-now");
    match quench_runtime_engine::residual::try_compile_standalone(&program, &facts, &out) {
        Ok(_) => panic!("the clock is not inside the standalone subset"),
        Err(reason) => eprintln!("the clock falls back: {reason}"),
    }
}
