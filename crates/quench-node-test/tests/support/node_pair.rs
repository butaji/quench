//! Running one command under `node` and under the shared worker, and requiring that both agree.
//! Included by each suite that compares the two runners, so every suite shares one definition.

use quench_node_test::case_process::{CaseObservation, observe_command};
use std::{process::Command, time::Duration};

pub type NodePair = [CaseObservation; 2];

/// The command that runs `executable`: Node itself, or the shared worker with its runner env set.
pub(super) fn runner_command(executable: &str) -> Command {
    let mut command = Command::new(executable);
    if executable != "node" {
        command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
    }
    command
}

/// Runs the command built by `configure` under Node and under the shared worker.
pub fn observe_node_pair(configure: impl Fn(&mut Command), timeout: Duration) -> NodePair {
    ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let mut command = runner_command(executable);
        configure(&mut command);
        observe_command(command, timeout).unwrap()
    })
}

/// A run is clean when it exits 0 and leaves stderr empty.
pub fn assert_clean_run(observation: &CaseObservation) {
    assert_eq!(
        observation.exit_code,
        Some(0),
        "{}",
        String::from_utf8_lossy(&observation.stderr)
    );
    assert!(
        observation.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&observation.stderr)
    );
}

/// Runs the command built by `configure` under Node and under the shared worker, then asserts
/// that both runs are clean and print the same stdout.
pub fn compare_node_command(configure: impl Fn(&mut Command), timeout: Duration) -> NodePair {
    let observations = observe_node_pair(configure, timeout);
    assert_node_pair_matches(&observations, assert_clean_run);
    assert_eq!(observations[0].stdout, observations[1].stdout);
    observations
}

/// Neither run may time out, and each must satisfy `check`.
pub fn assert_node_pair_matches(observations: &NodePair, check: impl Fn(&CaseObservation)) {
    for observation in observations {
        assert!(!observation.timed_out);
        check(observation);
    }
}
