//! The builder processes of the startup snapshots: a scheduled build of a snapshot or image,
//! its lock and its publication, and the bootstrap a snapshot of each kind holds.

use super::*;

/// The snapshot at `path`, mapped; when there is none, starts a process that builds it for
/// the next run, unless one is building it already.
pub(crate) fn load_or_schedule(path: &std::path::Path) -> Option<quench_runtime::KeptBytes> {
    if let Some(bytes) = crate::host::compile_cache::map_file(path) {
        return Some(bytes);
    }
    schedule(path, SNAPSHOT_BUILD_ENV);
    None
}

/// Starts a process that builds `path` for the next run (this executable with `variable` set
/// to `path`), unless one is building it already.
pub(crate) fn schedule(path: &std::path::Path, variable: &str) -> Option<()> {
    let lock = path.with_extension(LOCK_EXTENSION);
    let stale = std::fs::metadata(&lock)
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age > STALE_BUILD));
    if stale {
        remove_unfinished_writes(path);
        let _ = std::fs::remove_file(&lock);
    }
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .ok()?;
    let started = crate::shared_run::current_executable()
        .ok()
        .and_then(|executable| {
            let mut builder = std::process::Command::new(executable);
            builder
                .env(variable, path)
                .current_dir("/")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            // Its own process group, so a signal to this process's group (a terminal's interrupt,
            // a supervisor ending the run) does not end the build it outlives.
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut builder, 0);
            builder.spawn().ok()
        });
    if started.is_none() {
        let _ = std::fs::remove_file(&lock);
    }
    started.map(drop)
}
/// Builds the snapshot a process with this one's inputs restores, into `path`: runs the
/// bootstrap to the snapshot point with an empty entry and writes the VM and host state.
pub(crate) fn build(path: &std::path::Path) -> Result<(), String> {
    publish(path, |temporary| {
        let kind = SnapshotKind::of_path(path)
            .ok_or_else(|| format!("{} names no snapshot kind", path.display()))?;
        std::fs::write(temporary, bootstrap_bytes(kind, None)?).map_err(|error| error.to_string())
    })
}

/// The snapshot of kind `kind`: the bootstrap run to the snapshot point with an empty entry,
/// in `mode` where given.
pub(crate) fn bootstrap_bytes(
    kind: SnapshotKind,
    mode: Option<quench_runtime::ExecutionMode>,
) -> Result<Vec<u8>, String> {
    let executable = crate::shared_run::current_executable().map_err(|error| error.to_string())?;
    let mut host = crate::host::NodeHost::new(vec![executable.to_string_lossy().into_owned()]);
    host.building_snapshot = Some(kind);
    let mut runtime = quench_runtime::Runtime::new(host);
    if let Some(mode) = mode {
        runtime.set_execution_mode(mode);
    }
    let program = empty_entry(&mut runtime)?;
    runtime.build_snapshot(&program, |host, writer| host.write_snapshot(writer, false))
}

/// The empty entry a snapshot is built and restored with.
pub(crate) fn empty_entry(
    runtime: &mut quench_runtime::Runtime<crate::host::NodeHost>,
) -> Result<quench_runtime::ResidualProgram, String> {
    runtime
        .compile_entry(quench_runtime::ExecutionRequest {
            source: "",
            name: "[startup snapshot]",
            kind: quench_runtime::SourceKind::Script,
        })
        .map_err(|error| format!("{error:?}"))
}

/// Builds `path` as a scheduled builder (`schedule`): `write` fills an unfinished file that
/// then replaces `path` whole, so no process maps a partial one.
pub(crate) fn publish(
    path: &std::path::Path,
    write: impl FnOnce(&std::path::Path) -> Result<(), String>,
) -> Result<(), String> {
    let result = (|| {
        let temporary = unfinished_write(path, std::process::id());
        let written = write(&temporary)
            .and_then(|()| std::fs::rename(&temporary, path).map_err(|error| error.to_string()));
        if let Err(error) = written {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
        if let Some(builds) = path.parent().and_then(std::path::Path::parent) {
            crate::host::compile_cache::remove_other_builds(builds);
        }
        Ok(())
    })();
    // A failed build keeps its lock until it is stale (`STALE_BUILD`), so the processes that
    // find no snapshot meanwhile boot without one rather than each starting the build again.
    if result.is_ok() {
        let _ = std::fs::remove_file(path.with_extension(LOCK_EXTENSION));
    }
    result
}

/// The file builder `pid` writes `path`'s snapshot into before renaming it to `path`, so no
/// process maps a partly written snapshot.
pub(super) fn unfinished_write(path: &std::path::Path, pid: u32) -> std::path::PathBuf {
    path.with_extension(format!("{SNAPSHOT_EXTENSION}.{pid}"))
}

/// Removes the unfinished writes of `path`'s builders, which only a builder that died leaves.
pub(super) fn remove_unfinished_writes(path: &std::path::Path) {
    let (Some(directory), Some(prefix)) = (
        path.parent(),
        unfinished_write(path, 0).file_name().map(|name| {
            let name = name.to_string_lossy();
            name[..name.len() - 1].to_owned()
        }),
    ) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name
            .strip_prefix(&prefix)
            .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
