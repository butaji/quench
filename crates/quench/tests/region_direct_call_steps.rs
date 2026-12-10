//! A loop region that calls a body by its entry pushes the callee's frame natively; a helper the
//! body's step calls reads that frame's registers, not the loop's, so it must not spill the frame
//! before linking it (TOD-2708, earley-boyer's `sc_isPair`). Node prints `50000`.
use std::process::Command;

#[test]
fn region_direct_call_steps_read_the_callee_in_every_mode() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/region_direct_call_steps.cjs"
    );
    // `--` ends the options: the default mode, every tier on.
    for flag in ["--no-jit", "--b-jit", "--u-jit", "--"] {
        let output = Command::new(env!("CARGO_BIN_EXE_quench"))
            .arg(flag)
            .arg(fixture)
            .env_remove("NODE_OPTIONS")
            .output()
            .expect("run quench");
        assert!(
            output.status.success(),
            "{flag}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "50000\n", "{flag}");
    }
}
