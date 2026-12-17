//! Node child-process conformance tests: process facts.

use super::*;
#[cfg(unix)]
use std::os::unix::process::CommandExt;

#[cfg(unix)]
regression!(local_socket_transport_exchanges_raw_bytes_with_an_external_process_and_unlinks_listener);
regression!(performance_lazy_interfaces);
regression!(native_performance_queries_preserve_identity_order_coercion_and_errors);
regression!(native_buffer_constructor_deprecation_follows_original_vm_filenames_and_process_flags);

#[cfg(target_os = "linux")]
#[test]
fn process_memory_reports_kernel_constraints_and_native_function_metadata() {
    compare_node_source(child_source!("process_memory_reports_kernel_constraints_and_native_function_metadata.js"), &[], Duration::from_secs(15));
}

#[cfg(target_os = "linux")]
regression!(process_memory_usage_reports_heap_and_external_backing_stores_like_node);

/// A `pre_exec` hook that lowers the soft data-segment limit of the child to `limit` bytes.
fn cap_data_segment(limit: u64) -> impl FnMut() -> std::io::Result<()> {
    move || {
        let mut current = std::mem::MaybeUninit::<libc::rlimit>::uninit();
        if unsafe { libc::getrlimit(libc::RLIMIT_DATA, current.as_mut_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut current = unsafe { current.assume_init() };
        current.rlim_cur = current.rlim_cur.min(limit as libc::rlim_t);
        if unsafe { libc::setrlimit(libc::RLIMIT_DATA, &current) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
#[test]
fn process_memory_constraints_respect_inherited_data_limits() {
    const DATA_LIMIT_BYTES: u64 = 12 * 1024 * 1024 * 1024;
    compare_node_command(
        |command| {
            command.args(["-e", child_source!("process_memory_reports_kernel_constraints_and_native_function_metadata.js")]);
            // The lower soft limit applies only to this test child, leaving the runner unchanged.
            unsafe {
                command.pre_exec(cap_data_segment(DATA_LIMIT_BYTES));
            }
        },
        Duration::from_secs(15),
    );
}

#[cfg(unix)]
regression!(os_priority_validation_native_system_errors_and_process_effects_match_node);

struct RunningChild(std::process::Child);

impl Drop for RunningChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for_ready_marker(child: &mut RunningChild, marker: &std::path::Path) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !marker.exists() {
        assert!(
            child.0.try_wait().unwrap().is_none(),
            "priority child exited before readiness"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "priority child did not become ready"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn os_priority_changes_are_visible_to_the_kernel_on_the_child_process_pid() {
    let directory = tempfile::tempdir().unwrap();
    let marker = directory.path().join("ready.json");
    let child = Command::new(env!("CARGO_BIN_EXE_run-parallel"))
        .env(quench::shared_run::CHILD_RUNNER_ENV, "1")
        .args(["-e", "const os=require('node:os');const priority=Math.min(19,os.getPriority()+1);os.setPriority(priority);require('node:fs').writeFileSync(process.argv[1],JSON.stringify(priority));setInterval(()=>{},1000)"])
        .arg(&marker)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut child = RunningChild(child);
    wait_for_ready_marker(&mut child, &marker);
    let expected: i32 = serde_json::from_slice(&std::fs::read(marker).unwrap()).unwrap();
    unsafe {
        *libc::__errno_location() = 0;
    }
    let actual = unsafe { libc::getpriority(libc::PRIO_PROCESS, child.0.id()) };
    assert_eq!(unsafe { *libc::__errno_location() }, 0);
    assert_eq!(actual, expected);
}

#[cfg(target_os = "linux")]
node_test! { process_native_cpu_resource_and_rss_facts_use_sdk_validation_and_live_os_data, "test-process-native-metrics.js", &["--expose-internals", "--no-warnings"] }
