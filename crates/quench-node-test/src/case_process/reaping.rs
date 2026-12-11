use super::*;

// Containers may have a PID 1 that does not reap orphaned fixture children.
// Adopt those children here so each case can reap its own process group.
#[cfg(target_os = "linux")]
pub(super) fn enable_child_subreaper() -> Result<(), String> {
    static SETUP: std::sync::OnceLock<Result<(), i32>> = std::sync::OnceLock::new();
    SETUP
        .get_or_init(|| {
            if unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) } == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error()
                    .raw_os_error()
                    .unwrap_or(libc::EINVAL))
            }
        })
        .map_err(|code| {
            format!(
                "enable fixture child reaping: {}",
                std::io::Error::from_raw_os_error(code)
            )
        })
}

#[cfg(target_os = "linux")]
pub(super) fn reap_process_group(group: libc::pid_t) -> Result<(), String> {
    loop {
        if unsafe { libc::waitpid(-group, std::ptr::null_mut(), 0) } >= 0 {
            continue;
        }
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::ECHILD) => return Ok(()),
            Some(libc::EINTR) => continue,
            _ => return Err(format!("reap fixture process group: {error}")),
        }
    }
}

#[cfg(target_os = "linux")]
pub(super) fn terminate_case_descendants(case_id: &str) {
    let marker = format!("{CASE_ID_ENV}={case_id}");
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<libc::pid_t>().ok())
            else {
                continue;
            };
            let matches = fs::read(entry.path().join("environ")).is_ok_and(|contents| {
                contents
                    .split(|byte| *byte == 0)
                    .any(|value| value == marker.as_bytes())
            });
            if matches {
                unsafe {
                    libc::kill(pid, libc::SIGKILL);
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub fn cleanup_adopted_children() {
    use std::time::Instant;

    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let children = adopted_children();
        if children.is_empty() {
            return;
        }
        for child in children {
            unsafe {
                libc::kill(child, libc::SIGKILL);
            }
        }
        reap_without_blocking();
        if Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Direct children of every thread in this process, sorted and without duplicates.
#[cfg(target_os = "linux")]
fn adopted_children() -> Vec<libc::pid_t> {
    let task_root = format!("/proc/{}/task", std::process::id());
    let mut children = Vec::new();
    if let Ok(tasks) = fs::read_dir(task_root) {
        for task in tasks.flatten() {
            let path = task.path().join("children");
            if let Ok(contents) = fs::read_to_string(path) {
                children.extend(
                    contents
                        .split_whitespace()
                        .filter_map(|pid| pid.parse::<libc::pid_t>().ok()),
                );
            }
        }
    }
    children.sort_unstable();
    children.dedup();
    children
}

/// Reap every exited child that is already waiting, without blocking.
#[cfg(target_os = "linux")]
fn reap_without_blocking() {
    loop {
        let waited = unsafe { libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) };
        if waited > 0 {
            continue;
        }
        break;
    }
}

#[cfg(not(target_os = "linux"))]
pub fn cleanup_adopted_children() {}
