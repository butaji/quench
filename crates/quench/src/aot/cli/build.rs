use super::*;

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
        .args([
            "build",
            "--locked",
            "--profile",
            &options.profile,
            "-p",
            "quench",
        ]);
    if !support.allows_dynamic_source() {
        let features = support_features(graph, support);
        cargo.args(["--no-default-features", "--features", &features]);
    }
    cargo.args(["--lib", "--message-format=json"]);
    cargo
}
