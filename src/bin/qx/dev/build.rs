//! Building the crate's own binaries with cargo: the one place `qx` runs rustc, for the counting
//! build of `qx prof` and the rebuilds of `qx watch`. `CARGO` names the cargo to run, as cargo
//! itself sets it for the programs it starts.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::session::root;

/// The package of the engine: the root package of the workspace.
const PACKAGE: &str = "qx";
/// The binary the programs under measurement run on.
pub const ENGINE: &str = "quench-exp";
/// The profile of every loop build (`qx prim`, `qx watch`, `bench/*.sh`): no LTO, incremental, so a
/// one-line Rust edit rebuilds in seconds. The fat-LTO `release` profile (80-100 s per edit) is for
/// distribution and official numbers only.
pub const LOOP_PROFILE: &str = "release-thin";

/// The target directory of the running `qx`, `target/<profile>/qx` under it: the one directory every
/// build of the crate writes to (the host target; cargo puts no triple in its path).
pub fn target_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    exe.ancestors().find(|a| a.file_name().is_some_and(|n| n == "target")).map(Path::to_path_buf).ok_or_else(|| "qx is not under target/<profile>".into())
}

/// Where `cargo build --profile PROFILE --target-dir DIR` puts `ENGINE`.
pub fn engine_in(dir: &Path, profile: &str) -> PathBuf {
    dir.join(profile).join(ENGINE)
}

/// The `qx` the loop builds: `LOOP_PROFILE`'s, in the target directory of the running `qx`.
pub fn loop_qx() -> Result<PathBuf, String> {
    Ok(target_dir()?.join(LOOP_PROFILE).join("qx"))
}

/// Builds `ENGINE` (and `qx` with `with_qx`) under `profile` into `dir`, with `features`.
/// Returns the build's output so a caller can show errors.
pub fn cargo(profile: &str, dir: &Path, features: &[&str], with_qx: bool) -> Command {
    let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    c.current_dir(root()).env("RUSTC_BOOTSTRAP", "1").args(["build", "--profile", profile, "--target-dir"]).arg(dir);
    c.args(["-p", PACKAGE, "--bin", ENGINE]);
    if with_qx {
        c.args(["-p", "qx", "--bin", "qx"]);
    }
    if !features.is_empty() {
        let qualified: Vec<String> = features.iter().map(|f| format!("{PACKAGE}/{f}")).collect();
        c.arg("--features").arg(qualified.join(","));
    }
    c
}

/// Rebuilds `qx` and the bootstrap under `LOOP_PROFILE`, in the target directory of the running `qx`.
pub fn rebuild_self() -> Result<(), String> {
    run(cargo(LOOP_PROFILE, &target_dir()?, &[], true))
}

/// Builds the bootstrap under `LOOP_PROFILE` (only it, not `qx`), and returns its path.
pub fn build_engine() -> Result<PathBuf, String> {
    let target = target_dir()?;
    run(cargo(LOOP_PROFILE, &target, &[], false))?;
    Ok(engine_in(&target, LOOP_PROFILE))
}

/// Runs a build to completion, showing its errors.
pub fn run(mut c: Command) -> Result<(), String> {
    let out = c.output().map_err(|e| format!("cargo: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&out.stderr).lines().filter(|l| !l.trim_start().starts_with("Compiling")).collect::<Vec<_>>().join("\n"))
}
