//! Exercise both front ends through the same executable and the same operation counts.
#![cfg(all(feature = "source", feature = "jit"))]

use std::path::Path;
use std::process::Command;

#[test]
fn list_comparison_twins_agree_on_both_exits() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../quench-bench/lua/primitives/list");
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        for variant in ["plain", "direct", "method"] {
            for language in ["lua", "js"] {
                let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
                command
                    .env_remove("NODE_OPTIONS")
                    .args(flag)
                    .arg(root.join("control").with_extension(language))
                    .args(["1024", variant]);
                let output = command.output().expect("run primitive");
                assert!(
                    output.status.success(),
                    "{command:?} failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                // Only the six-versus-seven pair is shorter. Check each side
                // against the oracle so a shared bug cannot pass by agreement.
                assert_eq!(output.stdout, b"1024\n", "{command:?}");
            }
        }
    }
}
