//! Cached reads and writes across collections made by a native call.
use std::process::Command;

fn check_modes(fixture: &str, expected: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture);
    for flag in ["--no-jit", "--b-jit", "--u-jit", "--"] {
        let output = Command::new(env!("CARGO_BIN_EXE_quench"))
            .arg("--expose-gc")
            .arg(flag)
            .arg(&path)
            .env_remove("NODE_OPTIONS")
            .output()
            .expect("run quench");
        assert!(
            output.status.success(),
            "{fixture} {flag}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "{fixture} {flag}"
        );
    }
}

#[test]
fn lane_caches_retire_at_a_collection_in_every_mode() {
    check_modes("gc_lane_caches.cjs", "1969471\n1800615560\n");
}

#[test]
fn known_store_widens_and_keeps_the_last_reference_live() {
    check_modes("gc_known_store.cjs", "7620 7.5\n56 3\n");
}
