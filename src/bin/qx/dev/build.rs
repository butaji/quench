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

/// The target triple directory and the target directory of the running `qx`:
/// `target/<triple>/<profile>/qx`.
pub fn target_of_self() -> Result<(PathBuf, String), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dirs: Vec<_> = exe.ancestors().skip(1).take(3).collect();
    let [_profile, triple, target] = dirs[..] else { return Err("qx is not under target/<triple>/<profile>".into()) };
    Ok((target.to_path_buf(), triple.file_name().unwrap_or_default().to_string_lossy().into_owned()))
}

/// Where `cargo build --profile PROFILE --target-dir DIR` puts `ENGINE`.
pub fn engine_in(dir: &Path, profile: &str) -> Result<PathBuf, String> {
    let (_, triple) = target_of_self()?;
    Ok(dir.join(triple).join(profile).join(ENGINE))
}

/// The `qx` the loop builds: `LOOP_PROFILE`'s, in the target directory of the running `qx`.
pub fn loop_qx() -> Result<PathBuf, String> {
    let (target, triple) = target_of_self()?;
    Ok(target.join(triple).join(LOOP_PROFILE).join("qx"))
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
    let (target, _) = target_of_self()?;
    run(cargo(LOOP_PROFILE, &target, &[], true))
}

/// Builds the bootstrap under `LOOP_PROFILE` (only it, not `qx`), and returns its path.
pub fn build_engine() -> Result<PathBuf, String> {
    let (target, _) = target_of_self()?;
    run(cargo(LOOP_PROFILE, &target, &[], false))?;
    engine_in(&target, LOOP_PROFILE)
}

/// Runs a build to completion, showing its errors.
pub fn run(mut c: Command) -> Result<(), String> {
    let out = c.output().map_err(|e| format!("cargo: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&out.stderr).lines().filter(|l| !l.trim_start().starts_with("Compiling")).collect::<Vec<_>>().join("\n"))
}
