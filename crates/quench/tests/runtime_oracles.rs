#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn handlers_keep_only_enclosing_with_scopes() {
    node_both_modes::matches_node("catch_scope.cjs", &[]);
}

#[test]
fn initializer_plans_and_array_backing_transitions_match_node() {
    node_both_modes::matches_node("initializer_and_backing.cjs", &[]);
}

#[test]
fn ascii_replacement_preserves_boundaries_and_templates() {
    node_both_modes::matches_node("ascii_replace.cjs", &[]);
}

#[test]
fn loops_observe_captured_slot_writes() {
    node_both_modes::matches_node("environment_read.cjs", &[]);
}

#[test]
fn inherited_reads_agree_before_and_after_layout_adoption() {
    node_both_modes::matches_node("inherited_layout.cjs", &[]);
}

#[test]
fn polymorphic_reads_distinguish_absence_from_a_prototype_slot() {
    node_both_modes::matches_node("inherited_reads.cjs", &[]);
}

#[test]
fn options_do_not_execute_the_entry_during_residual_selection() {
    node_both_modes::matches_node("entry_once.cjs", &["--no-warnings"]);
}

#[test]
fn indexed_strings_do_not_supply_dense_array_views_to_hot_loops() {
    node_both_modes::matches_node("string_index.cjs", &[]);
}

#[test]
fn fused_return_reads_the_new_result_across_integer_overflow() {
    node_both_modes::matches_node("fused_return.cjs", &[]);
}

#[cfg(all(
    feature = "native-execution",
    feature = "source",
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[test]
fn fused_return_compiles_without_an_interpreter_fallback() {
    use std::{path::Path, process::Command};

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fused_return.cjs");
    let image = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fused-return");
    let built = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(&source)
        .arg("-o")
        .arg(&image)
        .args(["--profile", "experiment"])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let expected = Command::new("node").arg(source).output().unwrap();
    let actual = Command::new(image).output().unwrap();
    assert!(expected.status.success());
    assert_eq!(actual.status.code(), expected.status.code());
    assert_eq!(actual.stdout, expected.stdout);
}
