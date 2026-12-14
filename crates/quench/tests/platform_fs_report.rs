//! Platform filesystem and report settings match the local Node oracle.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn platform_fs_report_matches_node_in_both_modes() {
    node_both_modes::matches_node("platform_fs_report.cjs", &["--expose-gc"]);
}
