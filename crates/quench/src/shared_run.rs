//! Thin shared-run re-export that plugs `aot::run_image` into `run_shared_cli`.

pub use quench_node::shared_run::*;

/// Parse the development CLI's entry form, trying closed-world AOT images first when enabled.
pub fn run_shared_cli(
    arguments: impl IntoIterator<Item = String>,
) -> Result<std::process::ExitCode, String> {
    #[cfg(feature = "native-execution")]
    let run_image = Some(crate::aot::run_image as quench_node::shared_run::ImageRunner);
    #[cfg(not(feature = "native-execution"))]
    let run_image = None;
    quench_node::shared_run::run_shared_cli_with_image_runner(arguments, run_image)
}
