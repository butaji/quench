//! Node-API addons: a contract addon built against the pinned Node headers runs on Node and
//! Quench, and both must print the same observations.

// The contract addon links against the host's headers and the shared VM's addon support, which
// the suite runs on Linux; every item here is unused elsewhere.
#![cfg(target_os = "linux")]

#[path = "support/node_pair.rs"]
mod node_pair;

use node_pair::{compare_node_command, observe_node_pair};
use std::{path::Path, process::Command, time::Duration};

const CONTRACT_SOURCE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/node-tests/napi/napi_contract.c"
);
const CONTRACT_DRIVER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/node-tests/napi/napi_contract.cjs"
);
const CXX_SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/node-tests/napi/napi_cxx.cc");
const CXX_DRIVER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/node-tests/napi/napi_cxx.cjs");
const NODE_HEADERS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/node/src");
const CONTRACT_TIMEOUT: Duration = Duration::from_secs(30);

/// Builds `source` into `directory/name` as a Node-API shared object with `compiler`.
fn build_addon(compiler: std::ffi::OsString, source: &str, directory: &Path, name: &str) -> std::path::PathBuf {
    let addon = directory.join(name);
    let status = Command::new(compiler)
        .args(["-shared", "-fPIC", "-O1", "-I", NODE_HEADERS, "-o"])
        .arg(&addon)
        .arg(source)
        .arg("-lpthread")
        .status()
        .expect("a compiler builds the addon");
    assert!(status.success(), "addon compilation failed: {source}");
    addon
}

fn build_contract(directory: &Path) -> std::path::PathBuf {
    let compiler = std::env::var_os("CC").unwrap_or_else(|| "cc".into());
    build_addon(compiler, CONTRACT_SOURCE, directory, "napi_contract.node")
}

#[test]
fn native_addon_contract_matches_node() {
    let directory = tempfile::tempdir().unwrap();
    let addon = build_contract(directory.path());
    compare_node_command(
        |command| {
            command.arg(CONTRACT_DRIVER).arg(&addon);
        },
        CONTRACT_TIMEOUT,
    );
}

#[test]
fn native_cxx_addon_matches_node() {
    let directory = tempfile::tempdir().unwrap();
    let compiler = std::env::var_os("CXX").unwrap_or_else(|| "c++".into());
    let addon = build_addon(compiler, CXX_SOURCE, directory.path(), "napi_cxx.node");
    compare_node_command(
        |command| {
            command.arg(CXX_DRIVER).arg(&addon);
        },
        CONTRACT_TIMEOUT,
    );
}

#[cfg(target_os = "linux")]
#[test]
fn missing_and_unregistered_addons_fail_like_node() {
    let directory = tempfile::tempdir().unwrap();
    let empty = directory.path().join("empty.node");
    let status = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()))
        .args(["-shared", "-fPIC", "-x", "c", "-o"])
        .arg(&empty)
        .arg("/dev/null")
        .status()
        .unwrap();
    assert!(status.success());
    let invalid = directory.path().join("invalid.node");
    std::fs::write(&invalid, "not an object file\n").unwrap();
    let source = format!(
        "for (const path of [{:?}, {:?}, {:?}]) {{ try {{ require(path); }} catch (error) {{ \
         console.log(error.constructor.name, error.code, error.message, Object.keys(error)); }} }} \
         console.log(process.dlopen.name, process.dlopen.length);",
        empty.display(),
        invalid.display(),
        directory.path().join("missing.node").display(),
    );
    let observations = observe_node_pair(
        |command| {
            command.args(["-e", &source]);
        },
        CONTRACT_TIMEOUT,
    );
    assert_eq!(observations[0].exit_code, Some(0));
    assert_eq!(
        String::from_utf8_lossy(&observations[0].stdout),
        String::from_utf8_lossy(&observations[1].stdout)
    );
}
