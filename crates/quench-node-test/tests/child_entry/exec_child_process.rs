//! Node child-process conformance tests: exec child process.

use super::*;

#[test]
fn embedding_children_execute_node_arguments_instead_of_the_suite() {
    for (source, exit_code, stdout) in [
        ("console.log('child-entry')", 0, b"child-entry\n".as_slice()),
        ("process.exit(7)", 7, b"".as_slice()),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_run-parallel"));
        command
            .env(quench::shared_run::CHILD_RUNNER_ENV, "1")
            .args(["-e", source]);
        let observation =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(5))
                .unwrap();
        assert!(!observation.timed_out);
        assert_eq!(observation.exit_code, Some(exit_code));
        assert_eq!(observation.stdout, stdout);
        assert!(observation.stderr.is_empty());
    }
}
regression!(callbackify_matches_node_descriptors_receivers_and_tick_order);
regression!(exec_file_matches_node_output_limits_errors_and_completion);
regression!(exec_normalization_and_collection_match_node);
regression!(promisified_child_execution_matches_node_capabilities_and_validation);
regression!(destroyed_child_streams_release_shell_descendant_close_waiting);
regression!(exec_reports_kill_override_errors_through_its_callback);
regression!(shell_argument_deprecation_is_shared_and_emitted_once);

#[test]
fn child_stdout_without_newline_is_visible_before_stdin_response() {
    const SOURCE: &str = r#"
const {spawn}=require('child_process');const assert=require('assert');
const source="const timer=setInterval(()=>{},1000);process.stdin.on('data',chunk=>{clearInterval(timer);console.log('ack:'+chunk.toString())});process.stdout.write('ready');";
const child=spawn(process.execPath,['-e',source]);let output='',replied=false;
child.stdout.on('data',chunk=>{output+=chunk;if(!replied&&output==='ready'){replied=true;assert.strictEqual(child.kill(0),true);child.stdin.end('input')}});
child.on('error',error=>{throw error});child.on('close',(code,signal)=>{assert.strictEqual(code,0);assert.strictEqual(signal,null);assert.strictEqual(replied,true);assert.strictEqual(output,'readyack:input\n');console.log('complete')});
"#;
    assert_eq!(
        compare_node_source_within(SOURCE, &[], Duration::from_secs(5))[0].stdout,
        b"complete\n"
    );
}
regression!(worker_exec_argv_flag_validation_matches_node);

#[test]
fn child_process_original_sdk_mocktracker_intercepts_real_native_spawn() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-child-process-sdk-mocktracker-native-spawn.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn child_process_original_sdk_mocktracker_null_stdio_error_lifecycle() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-child-process-sdk-mocktracker-null-stdio-errors.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn child_process_original_sdk_mocktracker_null_stdio_timeout_lifecycle() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-child-process-sdk-mocktracker-null-stdio-timeout.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn child_process_direct_spawn_validates_in_sdk_order_and_closes_with_errno() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-child-process-direct-spawn-validation-errors.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
