//! Node child-process conformance tests: os facts.

use super::*;

#[cfg(target_os = "linux")]
regression!(os_cpus_reports_online_linux_facts_and_millisecond_times);

#[cfg(unix)]
regression!(os_tmpdir_uses_live_nonempty_environment_precedence_and_removes_one_slash);

#[cfg(target_os = "linux")]
regression!(os_load_and_uptime_use_kernel_data_and_return_fresh_results);
