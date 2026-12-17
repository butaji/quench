//! Exercise the same algorithms and work counts through one executable.
#![cfg(all(feature = "source", feature = "jit"))]

use std::path::Path;
use std::process::Command;

const LIST: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../quench-bench/lua/primitives/list"
);

fn check(source: &str, language: &str, variant: &[&str], rounds: u64, expected: u64) {
    let file = Path::new(LIST).join(source).with_extension(language);
    for flag in [None, Some("--no-jit"), Some("--b-jit"), Some("--u-jit")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
        command
            .env_remove("NODE_OPTIONS")
            .args(flag)
            .arg(&file)
            .arg(rounds.to_string())
            .args(variant);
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
            check("control", language, &[variant], 1024, 1024);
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
                check("kernel", language, &[name], rounds, rounds * scale);
            }
            #[cfg(feature = "wasm")]
            check("kernel", "wasm.js", &[name], rounds, rounds * scale);
        }
    }
}

#[test]
fn list_paired_walk_preserves_exits_across_depths() {
    // Independent reference over remaining lengths, without the replay arrays.
    fn visit(x: u32, y: u32, z: u32, single: bool, counts: &mut [u32; 3]) -> u32 {
        counts[0] += 1;
        // The replay can drop a common prefix. The call tree always uses the original lengths.
        let skip = if single { x.min(y) - 1 } else { 0 };
        counts[1] += x.min(y) - skip;
        if y - skip >= x - skip {
            return z;
        }
        counts[2] += counts[0];
        let a = visit(x - 1, y, z, single, counts);
        let b = visit(y - 1, z, x, single, counts);
        let c = visit(z - 1, x, y, single, counts);
        visit(a, b, c, single, counts)
    }

    for (variant, extra, steps) in [
        (Some("single"), 0, 2809),
        (None, 0, 18050),
        (Some("extended"), 16, 18050 + 16 * 2809),
    ] {
        let mut counts = [0; 3];
        assert_eq!(
            visit(
                15 + extra,
                10 + extra,
                6 + extra,
                variant == Some("single"),
                &mut counts
            ),
            10 + extra
        );
        assert_eq!(counts, [2809, steps, 972178]);
        let mut args = vec!["paired_walk"];
        args.extend(variant);
        for language in ["lua", "js", "wasm.js"] {
            if language == "wasm.js" && !cfg!(feature = "wasm") {
                continue;
            }
            // Cover both initial execution and the steady window used by
            // the primitive board (rounds 24 through 56).
            for rounds in [1, 56] {
                check(
                    "kernel",
                    language,
                    &args,
                    rounds,
                    rounds * u64::from(counts[2]),
                );
            }
        }
    }
}

#[test]
fn list_links_follow_the_current_receiver_across_the_backedge() {
    // The serial loop reads x.next twice through a temporary that dies before
    // the backedge. Its root x is loop-carried, so neither link is invariant.
    for rounds in [0, 1_000_003] {
        let x = 2 * rounds % 32;
        for (variant, y) in [("serial", 1), ("parallel", x + 1)] {
            let expected = x * 32 + y;
            for language in ["lua", "js"] {
                check("links", language, &[variant], rounds, expected);
            }
            #[cfg(feature = "wasm")]
            check("links", "wasm.js", &[variant], rounds, expected);
        }
    }
}
