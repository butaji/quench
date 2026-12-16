//! Live OpenSSL provider facts and the FIPS generation transitions, checked in an isolated process.

use super::*;

/// Marks the isolated child process; its presence selects the transition checks.
const FIPS_CHILD_ENV: &str = "QUENCH_PROVIDER_FACTS_FIPS_TEST_CHILD";
/// Printed by the child once every transition has been checked.
const FIPS_CHILD_COMPLETED: &str = "quench-provider-fips-child-transitions-complete";

#[test]
fn live_provider_and_generation() {
    assert!(names(Kind::Cipher).contains(&"aes-128-gcm".into()));
    assert!(names(Kind::Mac).contains(&"hmac".into()));
    assert!(!key_available("SHA-256"));
    assert!(key_available("Ed25519"));
    // OpenSSL default properties are process-global; mutating them here
    // races every concurrently running crypto/TLS test. Re-enter only this
    // exact test in a dedicated process, preserving the real transition test.
    if std::env::var(FIPS_CHILD_ENV).ok().as_deref() == Some("1") {
        fips_transitions_in_child();
    } else {
        fips_transitions_in_isolated_process();
    }
}

/// Flips FIPS on and off, checking the generation counter at every step.
fn fips_transitions_in_child() {
    let before = fips_enabled();
    let generation = fips_generation();
    assert!(set_fips(before));
    assert_eq!(fips_generation(), generation);
    assert!(set_fips(!before));
    assert_eq!(fips_enabled(), !before);
    assert_eq!(fips_generation(), generation + 1);
    assert!(set_fips(!before));
    assert_eq!(fips_generation(), generation + 1);
    assert!(set_fips(before));
    assert_eq!(fips_enabled(), before);
    assert_eq!(fips_generation(), generation + 2);
    eprintln!("{FIPS_CHILD_COMPLETED}");
}

/// Re-runs `live_provider_and_generation` alone in a child process, which must complete the transitions.
fn fips_transitions_in_isolated_process() {
    let before = fips_enabled();
    let generation = fips_generation();
    let (_, module) = module_path!().split_once("::").unwrap();
    let name = format!("{module}::live_provider_and_generation");
    let output = std::process::Command::new(crate::shared_run::current_executable().unwrap())
        .args(["--exact", &name, "--nocapture", "--test-threads=1"])
        .env(FIPS_CHILD_ENV, "1")
        .output()
        .expect("launch isolated OpenSSL provider transition test");
    assert!(output.status.success(), "child failed: {output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(FIPS_CHILD_COMPLETED),
        "child did not execute the actual transitions: {output:?}"
    );
    assert_eq!(fips_enabled(), before);
    assert_eq!(fips_generation(), generation);
}
