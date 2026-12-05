//! The snapshot tests: a restored host's module paths come from the receiving process, and an
//! incompatible bootstrap ABI is rejected before the host's state is read.

use super::*;
use crate::host::startup_snapshot::SnapshotKind;
use quench_runtime::{Engine, ResidualProgram, Runtime};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::rc::Rc;

/// The variable that makes a test process the worker of `restored_module_paths_use_the_receiving_process`,
/// in the directory it names.
const WORKER: &str = "QUENCH_TEST_MODULE_PATH_SNAPSHOT";
const SOURCE: &str = r#"
const Module = require('node:module');
const path = require('node:path');
const home = process.env.HOME;
const expected = home ? [path.resolve(home, '.node_modules'), path.resolve(home, '.node_libraries')] : [];
expected.push(path.resolve(process.execPath, '..', '..', 'lib', 'node'));
if (JSON.stringify(Module.globalPaths) !== JSON.stringify(expected)) throw new Error('stale module paths');
const descriptor = Object.getOwnPropertyDescriptor(Module, 'globalPaths');
if (!descriptor.writable || !descriptor.enumerable || !descriptor.configurable) throw new Error('path descriptor');
if (Module !== require('module')) throw new Error('module identity');
const before = Module.globalPaths;
Module._initPaths();
if (before === Module.globalPaths || JSON.stringify(before) !== JSON.stringify(Module.globalPaths)) throw new Error('initPaths copy');
"#;

#[test]
fn restored_module_paths_use_the_receiving_process() {
    if let Some(directory) = std::env::var_os(WORKER) {
        run_snapshot_worker(PathBuf::from(directory));
        return;
    }
    let directory = std::env::temp_dir().join(format!(
        "quench-module-path-snapshot-{}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).unwrap();
    for (building, home) in [
        (true, Some("/snapshot-builder-home")),
        (false, Some("/snapshot-receiver-home")),
        (false, Some("relative-home")),
        (false, Some("")),
        (false, None),
    ] {
        let output = snapshot_worker_output(building, home, &directory);
        assert!(
            output.status.success(),
            "{building} {home:?}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    }
    fs::remove_dir_all(directory).unwrap();
}

/// Runs this test as a worker process in `directory`, with `HOME` set to `home` (unset for `None`),
/// which builds the snapshots when `building`.
fn snapshot_worker_output(building: bool, home: Option<&str>, directory: &Path) -> Output {
    let mut command = Command::new(crate::shared_run::current_executable().unwrap());
    command
        .env_clear()
        .env(WORKER, directory)
        .env("RUST_MIN_STACK", "35651584")
        .args([
            "--exact",
            "host::node_host::snapshot::tests::restored_module_paths_use_the_receiving_process",
            "--nocapture",
        ]);
    if building {
        command.env("QUENCH_TEST_BUILD_SNAPSHOT", "1");
    }
    if let Some(home) = home {
        command.env("HOME", home);
    }
    command.output().unwrap()
}

/// The worker: builds or restores the bootstrap and preloaded snapshots in `directory`, and runs
/// the program on each.
fn run_snapshot_worker(directory: PathBuf) {
    let program = Engine::specialize(SOURCE, "restored-paths.js").unwrap();
    let building = std::env::var_os("QUENCH_TEST_BUILD_SNAPSHOT").is_some(); // AUDIT(TOD-2544 #17) open work order (do it, then delete this comment; never delete it unfixed): read this switch from crates/quench-runtime/src/vm/switches.rs under the one truthiness rule, not an is_some() env check
    for (name, kind) in [
        ("bootstrap", SnapshotKind::Bootstrap),
        ("preloaded", SnapshotKind::Preloaded),
    ] {
        let file = directory.join(name);
        let mut host = NodeHost::new(vec!["quench".into()]);
        if building {
            host.building_snapshot = Some(kind);
        }
        let mut runtime = Runtime::new(host);
        if building {
            write_worker_snapshot(&mut runtime, &program, &file);
        } else {
            restore_worker_snapshot(&mut runtime, &program, &file);
        }
    }
}

/// Builds the snapshot of `program` at `file`, at rest of the building run.
fn write_worker_snapshot(runtime: &mut Runtime<NodeHost>, program: &ResidualProgram, file: &Path) {
    let bytes = runtime
        .build_snapshot(program, |host, writer| host.write_snapshot(writer, false))
        .unwrap();
    fs::write(file, bytes).unwrap();
}

/// Restores the snapshot at `file` into `runtime`, and runs `program` as its entry.
fn restore_worker_snapshot(
    runtime: &mut Runtime<NodeHost>,
    program: &ResidualProgram,
    file: &Path,
) {
    #[cfg(feature = "native-execution")]
    assert!(runtime.host_mut().accepts_native_bootstrap());
    let entry = runtime
        .restore_snapshot(Rc::new(fs::read(file).unwrap()), program, |host, reader| {
            host.read_snapshot(reader)
        })
        .unwrap();
    runtime.execute_restored(&entry).unwrap();
}

#[test]
fn incompatible_bootstrap_host_abi_is_rejected_before_host_state_is_read() {
    let program = Engine::specialize("", "host-abi.js").unwrap();
    let mut host = NodeHost::new(vec!["quench".into()]);
    host.building_snapshot = Some(crate::host::startup_snapshot::SnapshotKind::Bootstrap);
    let mut builder = Runtime::new(host);
    let bytes = builder
        .build_snapshot(&program, |_, writer| {
            writer.u64(crate::host::shared_vm::BOOTSTRAP_ABI.wrapping_add(1));
            Ok(())
        })
        .unwrap();
    let mut runtime = Runtime::new(NodeHost::new(vec!["quench".into()]));
    let error = runtime
        .restore_snapshot(Rc::new(bytes), &program, |host, reader| {
            host.read_snapshot(reader)
        })
        .unwrap_err();
    assert!(
        error.contains("Node bootstrap ABI does not match runtime"),
        "{error}"
    );
    assert!(!runtime.host_mut().bootstrapped);
}
