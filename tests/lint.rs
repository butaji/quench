//! The single-source gate: `qx lint` finds no fact written twice.

#[test]
fn each_fact_has_one_home() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_qx"))
        .arg("lint")
        .output()
        .expect("qx runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}
