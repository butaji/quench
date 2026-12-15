//! Compile a program as an experiment-profile AOT image.
use std::path::Path;
use std::process::{Command, Output};

/// Runs `quench compile` on `source` into `image` and returns the raw output for the caller to judge.
pub(crate) fn compile_experiment(source: &Path, image: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(source)
        .arg("-o")
        .arg(image)
        .args(["--profile", "experiment"])
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench compile")
}
