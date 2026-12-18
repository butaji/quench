//! Regression guard: loop headers with name/field/strict-store hint ops keep `CALL_LINK` intact.
use std::process::Command;

const LOOP_HEADER_HINT_PROGRAM: &str = r#"
var node = { next: null, v: 1 };
for (let i = 0; i < 4000; i++) node = { next: node, v: i + 1 };
function walk() {
    let sum = 0;
    while (node != null) { sum += node.v; node = node.next; }
    return sum;
}
function StrictBox(n) {
    "use strict";
    this.count = 0;
    while (this.count < n) { this.count = this.count + 1; }
    let hits = 0;
    while (typeof globalCounter === "undefined" && hits < n) { hits++; }
    return this.count + hits;
}
var total = walk() + new StrictBox(3000).count;
console.log(total);
"#;

const CROSS_PROGRAM_CALL_LINK_PROGRAM: &str = r#"
(0, eval)(`
  const xf = Object.defineProperty(function(a) { return a; }, "length", { get() { return 1; } });
  globalThis.plain_fn = function(a) { return a + ":" + xf.length; };
  globalThis.rest_fn = function(...args) {
    if (args.length !== xf.length) throw new Error("mismatch");
    return args[0];
  };
  globalThis.warm = function() {
    for (let i = 0; i < 500; i++) { plain_fn(i); rest_fn(i); }
  };
`);
const local_fn = function(a) { return "local:" + a; };
const call_poly = (fn, arg) => fn(arg);
const log = [];
for (let i = 0; i < 20; i++) { call_poly(local_fn, i); }
warm();
log.push(plain_fn("sync"), rest_fn("unix"));
log.push(call_poly(local_fn, 1), call_poly(plain_fn, 2), call_poly(rest_fn, "poly"));
(async () => {
  await Promise.resolve();
  warm();
  log.push(rest_fn("async"));
  console.log(log.join("|"));
})();
"#;

fn assert_modes_output(program: &str, expected: &str) {
    let mut outputs = Vec::new();
    for flag in [Some("--no-jit"), None, Some("--b-jit"), Some("--u-jit")] {
        let output = Command::new(env!("CARGO_BIN_EXE_quench"))
            .args(flag)
            .args(["-e", program])
            .env_remove("NODE_OPTIONS")
            .output()
            .expect("run quench");
        assert!(
            output.status.success(),
            "failed under {flag:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        outputs.push(String::from_utf8(output.stdout).expect("UTF-8 stdout"));
    }
    assert_eq!(outputs[0], expected);
    for actual in &outputs[1..] {
        assert_eq!(actual, &outputs[0]);
    }
}

#[test]
fn loop_header_name_and_strict_store_hints_keep_call_link() {
    assert_modes_output(LOOP_HEADER_HINT_PROGRAM, "8005001\n");
}

#[test]
fn cross_program_call_does_not_reuse_local_target_link() {
    assert_modes_output(CROSS_PROGRAM_CALL_LINK_PROGRAM, "sync:1|unix|local:1|2:1|poly|async\n");
}
