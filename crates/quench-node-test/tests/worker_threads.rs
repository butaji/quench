//! worker_threads: a contract script exercising ports across threads, transferred ports,
//! SharedArrayBuffer handoff through Atomics.wait, worker errors, exits, termination and
//! stdio must print the same observations on Node and Quench.

#[path = "support/node_pair.rs"]
mod node_pair;

use node_pair::compare_node_command;
use std::time::Duration;

const CONTRACT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/node-tests/workers/worker_contract.cjs"
);
const CONTRACT_TIMEOUT: Duration = Duration::from_secs(60);

#[test]
fn worker_threads_contract_matches_node() {
    compare_node_command(
        |command| {
            command.arg(CONTRACT);
        },
        CONTRACT_TIMEOUT,
    );
}
