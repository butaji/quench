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

#[test]
fn loop_header_name_and_strict_store_hints_keep_call_link() {
    let mut outputs = Vec::new();
    for flag in [Some("--no-jit"), None, Some("--b-jit"), Some("--u-jit")] {
        let output = Command::new(env!("CARGO_BIN_EXE_quench"))
            .args(flag)
            .args(["-e", LOOP_HEADER_HINT_PROGRAM])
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
    assert_eq!(outputs[0], "8005001\n");
    for actual in &outputs[1..] {
        assert_eq!(actual, &outputs[0]);
    }
}
