//! `qx build` writes a runtime binary that runs a Lua program: the image path, end to end. The
//! bootstrap `quench-exp` it needs is built beside `qx` by the same cargo invocation.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The binary's directory: `qx` and the bootstrap `quench-exp` are both in it.
fn bin_dir() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_qx")).parent().expect("qx has a directory").to_path_buf()
}

/// A scratch directory for this test's files, empty.
fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qx-image-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

#[test]
fn built_image_runs_a_lua_program() {
    let boot = bin_dir().join("quench-exp");
    assert!(boot.exists(), "the bootstrap {} is missing: build the workspace (cargo test --workspace)", boot.display());
    let dir = scratch();
    let image = dir.join("quench");
    let lua = dir.join("hi.lua");
    std::fs::write(&lua, "print(\"hi\", 1+2)\n").expect("write the program");
    let built = Command::new(env!("CARGO_BIN_EXE_qx")).arg("build").arg("-o").arg(&image).output().expect("run qx build");
    assert!(built.status.success(), "qx build failed: {}", String::from_utf8_lossy(&built.stderr));
    let run = Command::new(&image).arg(&lua).output().expect("run the built image");
    assert_eq!(run.status.code(), Some(0), "the image exited abnormally: {:?}", run.status);
    assert_eq!(String::from_utf8_lossy(&run.stdout), "hi\t3\n");
    let _ = std::fs::remove_dir_all(&dir);
}
