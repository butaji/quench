//! Node child-process conformance tests: child spawn options.

use super::*;

#[test]
#[cfg(unix)]
fn filesystem_descriptors_match_node_positioned_io_and_spawn_inheritance() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("descriptor.txt");
    let source = child_source!("filesystem_descriptors_match_node_positioned_io_and_spawn_inheritance.js");
    compare_node_command(
        |command| {
            command.args(["-e", source, path.to_str().unwrap()]);
        },
        Duration::from_secs(10),
    );
}

#[test]
fn child_environment_coercion_inheritance_and_undefined_match_node() {
    assert!(!compare_node_source(child_source!("child_environment_coercion_inheritance_and_undefined_match_node.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn tcp_reuse_port_shares_os_listeners_across_processes_like_node() {
    assert!(!compare_node_source(child_source!("tcp_reuse_port_shares_os_listeners_across_processes_like_node.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}

#[test]
fn child_launches_inherit_guest_cwd_and_resolve_relative_overrides() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(directory.path().join("nested/other")).unwrap();
    std::fs::write(
        directory.path().join("child.cjs"),
        "console.log(require('path').basename(process.cwd()))",
    )
    .unwrap();
    compare_node_command(
        |command| {
            command.current_dir(directory.path()).args(["-e", child_source!("child_launches_inherit_guest_cwd_and_resolve_relative_overrides.js")]);
        },
        Duration::from_secs(10),
    );
}

#[cfg(target_os = "linux")]
#[test]
fn children_inherit_directory_identity_after_rename_and_unlink() {
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(
            directory.path().join("preload.cjs"),
            "globalThis.fromPreload=42",
        )
        .unwrap();
        let mut command = runner_command(executable);
        command.current_dir(directory.path()).args(["-e", child_source!("children_inherit_directory_identity_after_rename_and_unlink.js")]);
        let observation =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(5))
                .unwrap();
        assert!(!observation.timed_out);
        assert_eq!(
            observation.exit_code,
            Some(0),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        assert!(observation.stderr.is_empty());
        assert_eq!(observation.stdout, b"directory-identity\n");
    }
}
regression!(child_cwd_accepts_file_urls_and_bytes_and_rejects_invalid_paths_before_launch);
regression!(child_options_snapshot_getters_once_and_validate_common_fields_in_native_code);

#[cfg(target_os = "linux")]
regression!(child_identity_uses_kernel_credentials_sessions_and_spawn_error_boundaries);
regression!(child_file_and_argument_null_validation_preserves_node_codes_and_messages);
regression!(child_disposal_and_sync_shell_options_observe_public_hooks_and_native_validation);

#[cfg(unix)]
regression!(child_process_reference_state_and_public_handle_hooks_match_node_liveness);
regression!(process_execve_replaces_the_process_and_reports_errors_like_node);
