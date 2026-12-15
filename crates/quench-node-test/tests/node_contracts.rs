//! Contract scripts under `node-tests/` print observations that must be identical on Node
//! and Quench, with both exiting cleanly and writing nothing to stderr.

#[path = "support/node_pair.rs"]
mod node_pair;

use node_pair::compare_node_command;
use std::time::Duration;

const CONTRACT_TIMEOUT: Duration = Duration::from_secs(120);

fn assert_contract_matches_node(contract: &str) {
    let path = format!("{}/node-tests/{contract}", env!("CARGO_MANIFEST_DIR"));
    compare_node_command(
        |command| {
            command.arg(&path);
        },
        CONTRACT_TIMEOUT,
    );
}

/// Every record type, response code and transport case against a local DNS server, plus
/// system lookups.
#[test]
fn dns_contract_matches_node() {
    assert_contract_matches_node("dns/dns_contract.cjs");
}

/// The exact bytes v8.serialize writes, what deserializers and custom Serializer/Deserializer
/// subclasses read back, and the errors on both paths.
#[test]
fn v8_serdes_contract_matches_node() {
    assert_contract_matches_node("v8/serdes_contract.cjs");
}

/// Values only the V8 codec carries round-trip through `serialization: 'advanced'` children
/// running the same engine and running `node`.
#[test]
fn advanced_ipc_contract_matches_node() {
    assert_contract_matches_node("child_process/advanced_ipc_contract.cjs");
}

/// Primitives the console's writing methods write before and after `util` and
/// `diagnostics_channel` load, with and without `FORCE_COLOR`.
#[test]
fn console_primitive_log_contract_matches_node() {
    assert_contract_matches_node("console/primitive_log_contract.cjs");
}

/// Plain and nested objects and short arrays `console.log` writes before `inspect` loads,
/// and the values it leaves to `inspect`.
#[test]
fn console_inspect_contract_matches_node() {
    assert_contract_matches_node("console/inspect_contract.cjs");
}

/// Stdio write encodings, callback timing and argument errors.
#[test]
fn stdio_write_contract_matches_node() {
    assert_contract_matches_node("process/stdio_write_contract.cjs");
}

/// ESM loader error codes and messages, import attribute checks, CommonJS named exports
/// through re-export helpers, modifier-like regex classes and the EventEmitter shape.
#[test]
fn esm_loader_contract_matches_node() {
    assert_contract_matches_node("esm/loader_contract.mjs");
}
