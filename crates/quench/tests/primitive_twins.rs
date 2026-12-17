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
    // The call tree always uses original lengths. Record comparator
    // operands in call order, which reverses tail's first two operands.
    fn visit(x: u32, y: u32, z: u32, pairs: &mut Vec<(u32, u32)>) -> u32 {
        pairs.push((y, x));
        if y >= x {
            return z;
        }
        let a = visit(x - 1, y, z, pairs);
        let b = visit(y - 1, z, x, pairs);
        let c = visit(z - 1, x, y, pairs);
        visit(a, b, c, pairs)
    }

    let mut pairs = Vec::new();
    assert_eq!(visit(15, 10, 6, &mut pairs), 10);
    assert_eq!(pairs.len(), 2809);
    let mut exits = [0; 3];
    for &(x, y) in &pairs {
        exits[usize::from(x >= y) + usize::from(x > y)] += 1;
    }
    assert_eq!(exits, [702, 542, 1565]);

    for (variant, steps) in [
        (None, 18050),
        (Some("terminal"), 0),
        (Some("single"), 2809),
        (Some("extended"), 18050 + 16 * 2809),
        (Some("by_exit"), 18050),
        (Some("by_depth"), 18050),
        (Some("by_both"), 18050),
    ] {
        let mut ordered = pairs.clone();
        match variant {
            Some("by_exit") => ordered.sort_by_key(|(x, y)| x.cmp(y)),
            Some("by_depth") => ordered.sort_by_key(|&(x, y)| x.min(y)),
            Some("by_both") => ordered.sort_by_key(|&(x, y)| (x.min(y), x.cmp(&y))),
            Some("terminal" | "single") => {
                let retained = u32::from(variant == Some("single"));
                for (x, y) in &mut ordered {
                    let skip = (*x).min(*y) - retained;
                    *x -= skip;
                    *y -= skip;
                }
            }
            Some("extended") => {
                for (x, y) in &mut ordered {
                    *x += 16;
                    *y += 16;
                }
            }
            None => {}
            _ => unreachable!(),
        }
        assert_eq!(ordered.iter().map(|&(x, y)| x.min(y)).sum::<u32>(), steps);
        let checksum: u64 = ordered
            .iter()
            .enumerate()
            .filter(|(_, (x, y))| x < y)
            .map(|(position, _)| (position + 1) as u64)
            .sum();
        if matches!(variant, None | Some("terminal" | "single" | "extended")) {
            assert_eq!(checksum, 972178);
        }
        let mut args = vec!["paired_walk"];
        args.extend(variant);
        for language in ["lua", "js", "wasm.js"] {
            if language == "wasm.js" && !cfg!(feature = "wasm") {
                continue;
            }
            // Cover both initial execution and the steady window used by
            // the primitive board (rounds 24 through 56).
            for rounds in [1, 56] {
                check("kernel", language, &args, rounds, rounds * checksum);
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
            for args in [
                &[variant][..],
                &[variant, "wide"],
                &[variant, "regular", "mixed"],
                &[variant, "wide", "mixed"],
            ] {
                for language in ["lua", "js"] {
                    check("links", language, args, rounds, expected);
                }
                #[cfg(feature = "wasm")]
                check("links", "wasm.js", args, rounds, expected);
            }
        }
    }
}
