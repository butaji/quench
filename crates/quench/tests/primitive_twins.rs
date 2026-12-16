//! Exercise the same algorithms and work counts through one executable.
#![cfg(all(feature = "source", feature = "jit"))]

use std::path::Path;
use std::process::Command;

const LIST: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../quench-bench/lua/primitives/list"
);

fn check(source: &str, language: &str, variant: &str, rounds: u64, expected: u64) {
    let file = Path::new(LIST).join(source).with_extension(language);
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
        command
            .env_remove("NODE_OPTIONS")
            .args(flag)
            .arg(&file)
            .arg(rounds.to_string())
            .arg(variant);
        let output = command.output().expect("run primitive");
        assert!(
            output.status.success(),
            "{command:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        // Check against an independent oracle so a shared bug cannot pass by agreement.
        assert_eq!(
            output.stdout,
            format!("{expected}\n").as_bytes(),
            "{command:?}"
        );
    }
}

#[test]
fn list_comparison_twins_agree_on_both_exits() {
    for variant in ["plain", "direct", "method"] {
        for language in ["lua", "js"] {
            check("control", language, variant, 1024, 1024);
        }
    }
}

#[test]
fn list_kernels_agree_on_work_and_identity() {
    let cases = std::fs::read_to_string(Path::new(LIST).join("cases.tsv")).unwrap();
    for row in cases.lines().skip(1) {
        let [name, _, scale]: [&str; 3] = row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let scale: u64 = scale.parse().unwrap();
        for rounds in [0, 3] {
            for language in ["lua", "js"] {
                check("kernel", language, name, rounds, rounds * scale);
            }
            #[cfg(feature = "wasm")]
            check("kernel", "wasm.js", name, rounds, rounds * scale);
        }
    }
}
