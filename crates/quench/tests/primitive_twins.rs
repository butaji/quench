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

#[test]
fn list_paired_walk_preserves_exits_under_equal_extension() {
    // Independent reference over remaining lengths, without the replay arrays.
    fn visit(x: u32, y: u32, z: u32, counts: &mut [u32; 3]) -> u32 {
        counts[0] += 1;
        counts[1] += x.min(y);
        if y >= x {
            return z;
        }
        counts[2] += counts[0];
        let a = visit(x - 1, y, z, counts);
        let b = visit(y - 1, z, x, counts);
        let c = visit(z - 1, x, y, counts);
        visit(a, b, c, counts)
    }

    for extra in [0, 16] {
        let mut counts = [0; 3];
        assert_eq!(
            visit(15 + extra, 10 + extra, 6 + extra, &mut counts),
            10 + extra
        );
        assert_eq!(counts, [2809, 18050 + extra * 2809, 972178]);
        for language in ["lua", "js", "wasm.js"] {
            if language == "wasm.js" && !cfg!(feature = "wasm") {
                continue;
            }
            let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
            command
                .env_remove("NODE_OPTIONS")
                .arg(Path::new(LIST).join("kernel").with_extension(language))
                .args(["1", "paired_walk"]);
            if extra != 0 {
                command.arg("extended");
            }
            let output = command.output().unwrap();
            assert!(output.status.success(), "{command:?}: {output:?}");
            assert_eq!(
                output.stdout,
                format!("{}\n", counts[2]).as_bytes(),
                "{command:?}"
            );
        }
    }
}
