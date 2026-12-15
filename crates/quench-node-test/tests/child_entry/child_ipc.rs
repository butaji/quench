//! Node child-process conformance tests: child ipc.

use super::*;

#[test]
#[cfg(unix)]
fn child_ipc_stdio_maps_a_real_duplex_socket_at_standard_and_extra_descriptors() {
    let source = child_source!("child_ipc_stdio_maps_a_real_duplex_socket_at_standard_and_extra_descriptors.js");
    let node = Command::new("node")
        .arg("-p")
        .arg("process.execPath")
        .output()
        .unwrap();
    assert!(node.status.success());
    let node = String::from_utf8(node.stdout).unwrap();
    compare_node_command(
        |command| {
            command.args(["-e", source, node.trim()]);
        },
        Duration::from_secs(10),
    );
}

#[test]
#[cfg(unix)]
fn fork_json_ipc_matches_node_frames_callbacks_and_disconnect_lifecycle() {
    let directory = tempfile::tempdir().unwrap();
    let child = directory.path().join("ipc-child.cjs");
    std::fs::write(&child, child_source!("fork_json_ipc_matches_node_frames_callbacks_and_disconnect_lifecycle_child.cjs")).unwrap();
    let source = child_source!("fork_json_ipc_matches_node_frames_callbacks_and_disconnect_lifecycle.js");
    compare_node_command(
        |command| {
            command.args(["-e", source, child.to_str().unwrap()]);
        },
        Duration::from_secs(10),
    );
}

#[test]
fn ipc_counted_references_preserve_initial_state_explicit_overrides_and_exit() {
    for (methods, kept) in [
        ("['unrefCounted']", true),
        ("['refCounted','unrefCounted']", false),
        ("['refCounted','refCounted','unrefCounted']", true),
        ("['unref','refCounted','refCounted']", false),
        ("['ref','unrefCounted']", true),
        (
            "['unrefCounted','refCounted','refCounted','unrefCounted']",
            false,
        ),
    ] {
        let source = format!(
            child_source!("ipc_counted_references_preserve_initial_state_explicit_overrides_and_exit.js")
        );
        let observations = compare_node_source(&source, &[], Duration::from_secs(15));
        assert_eq!(
            String::from_utf8_lossy(&observations[1].stdout),
            if kept { "setup\nkept\n" } else { "setup\n" }
        );
    }
}

#[test]
fn ipc_process_counted_references_compose_with_implicit_listener_counts() {
    let observations = compare_node_source(child_source!("ipc_process_counted_references_compose_with_implicit_listener_counts.js"), &[], Duration::from_secs(15));
    let result: serde_json::Value = serde_json::from_slice(&observations[1].stdout).unwrap();
    assert_eq!(result["complete"], true);
}
regression!(advanced_ipc_serialization_carries_v8_values_like_node);
