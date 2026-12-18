//! Locating `DT_NEEDED` libraries in the order `ld.so` uses: the requester's `DT_RPATH` (only
//! without `DT_RUNPATH`), `LD_LIBRARY_PATH`, its `DT_RUNPATH`, the `ld.so.conf` directories, and
//! the system directories.

use super::Object;
use std::{
    ffi::{CStr, CString},
    fs,
    path::Path,
};

/// The libraries the host scope satisfies: they are never loaded from disk.
const HOST_LIBRARIES: [&str; 8] = [
    "libc.so.6",
    "libm.so.6",
    "libpthread.so.0",
    "libdl.so.2",
    "librt.so.1",
    "libutil.so.1",
    "libgcc_s.so.1",
    "ld-linux-x86-64.so.2",
];

const SYSTEM_DIRECTORIES: [&str; 6] = [
    "/lib/x86_64-linux-gnu",
    "/usr/lib/x86_64-linux-gnu",
    "/lib64",
    "/usr/lib64",
    "/lib",
    "/usr/lib",
];

const LD_SO_CONF: &str = "/etc/ld.so.conf";
const LD_LIBRARY_PATH: &str = "LD_LIBRARY_PATH";
/// How deeply `include` directives in `ld.so.conf` may nest.
const CONF_INCLUDE_DEPTH: u32 = 8;

/// Whether the host scope satisfies `name`.
pub(super) fn is_host_library(name: &str) -> bool {
    HOST_LIBRARIES.contains(&name)
}

/// The path of the library `name` that `requester` needs, as a C string.
pub(super) fn locate(name: &str, requester: &Object) -> Result<CString, String> {
    let candidates: Vec<String> = if name.contains('/') {
        vec![expand_origin(name, &requester.dir)]
    } else {
        search_dirs(requester)
            .into_iter()
            .map(|dir| format!("{dir}/{name}"))
            .collect()
    };
    candidates
        .into_iter()
        .find(|path| Path::new(path).is_file())
        .and_then(|path| CString::new(path).ok())
        .ok_or_else(|| format!("{name}: cannot open shared object file: No such file or directory"))
}

/// `path` with `$ORIGIN` and `${ORIGIN}` replaced by the requester's directory.
fn expand_origin(path: &str, origin: &str) -> String {
    path.replace("${ORIGIN}", origin).replace("$ORIGIN", origin)
}

/// The directories searched for a bare library name, in order, with `$ORIGIN` expanded.
fn search_dirs(requester: &Object) -> Vec<String> {
    let dynamic = &requester.dynamic;
    let mut dirs = Vec::new();
    if dynamic.runpath.is_none() {
        dirs.extend(requester.path_list(dynamic.rpath));
    }
    dirs.extend(env_dirs());
    dirs.extend(requester.path_list(dynamic.runpath));
    dirs.extend(ld_so_conf_dirs());
    dirs.extend(SYSTEM_DIRECTORIES.iter().map(|dir| dir.to_string()));
    dirs.iter().map(|dir| expand_origin(dir, &requester.dir)).collect()
}

/// The directories `LD_LIBRARY_PATH` names.
fn env_dirs() -> Vec<String> {
    std::env::var(LD_LIBRARY_PATH)
        .map(|value| {
            value
                .split(':')
                .filter(|dir| !dir.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// The directories `/etc/ld.so.conf` and the files it includes name.
fn ld_so_conf_dirs() -> Vec<String> {
    let mut dirs = Vec::new();
    collect_conf_dirs(Path::new(LD_SO_CONF), 0, &mut dirs);
    dirs
}

/// Appends the directories of one configuration file, following its `include` globs.
fn collect_conf_dirs(path: &Path, depth: u32, dirs: &mut Vec<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match line.strip_prefix("include ") {
            Some(pattern) if depth < CONF_INCLUDE_DEPTH => {
                for file in expand_glob(pattern.trim()) {
                    collect_conf_dirs(Path::new(&file), depth + 1, dirs);
                }
            }
            Some(_) => {}
            None => dirs.push(line.to_string()),
        }
    }
}

/// The paths a glob pattern matches, sorted as `glob(3)` sorts them; none when nothing matches.
fn expand_glob(pattern: &str) -> Vec<String> {
    let Ok(pattern) = CString::new(pattern) else {
        return Vec::new();
    };
    // SAFETY: glob fills the zeroed `glob_t` it is given, and globfree releases exactly that.
    unsafe {
        let mut found: libc::glob_t = std::mem::zeroed();
        if libc::glob(pattern.as_ptr(), 0, None, &mut found) != 0 {
            return Vec::new();
        }
        let paths = std::slice::from_raw_parts(found.gl_pathv, found.gl_pathc)
            .iter()
            .map(|&path| CStr::from_ptr(path).to_string_lossy().into_owned())
            .collect();
        libc::globfree(&mut found);
        paths
    }
}
