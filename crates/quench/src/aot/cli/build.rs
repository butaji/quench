use super::*;

/// How many ancestors of the running binary lead to the target directory: the binary itself is
/// the first ancestor, then its profile directory, then the target directory.
const EXE_ANCESTOR_OF_TARGET_DIR: usize = 2;

/// The target directory the support build uses: `CARGO_TARGET_DIR` when set, else the target
/// directory the running binary was built into (`target/<profile>/quench`), so the nested build
/// reuses that build's artifacts instead of compiling the runtime again into the checkout's default
/// target. The build lock sits in the same directory.
pub(super) fn build_target_dir(workspace: &Path) -> std::path::PathBuf {
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        return std::path::PathBuf::from(dir);
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.ancestors()
                .nth(EXE_ANCESTOR_OF_TARGET_DIR)
                .map(Path::to_path_buf)
        })
        .unwrap_or_else(|| workspace.join("target"))
}

/// The cargo command that builds the native execution support in `workspace`: the `quench`
/// library, with the features the image's support needs.
pub(super) fn support_build_command(
    options: &Options,
    support: NativeImageSupport,
    graph: &super::super::DependencyGraph,
    workspace: &Path,
) -> Command {
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(workspace)
        .env("RUSTC_BOOTSTRAP", "1")
        // No incremental cache: the runtime's incremental dirs grew past 16 GB and filled the disk.
        .env("CARGO_INCREMENTAL", "0")
        .args([
            "build",
            "--locked",
            "--profile",
            options.profile.as_str(),
            "-p",
            "quench",
        ]);
    if !support.allows_dynamic_source() {
        let features = support_features(graph, support);
        cargo.args(["--no-default-features", "--features", &features]);
    }
    cargo.arg("--target-dir").arg(build_target_dir(workspace));
    // A job cap unless the environment sets one: uncapped, cargo runs a rustc per CPU, and the
    // quench-runtime-engine codegen alone peaks near 5.5 GB.
    if std::env::var_os("CARGO_BUILD_JOBS").is_none() {
        cargo.args(["--jobs", "2"]);
    }
    cargo.args(["--lib", "--message-format=json"]);
    cargo
}
