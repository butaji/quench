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

/// The Lua programs the built image runs, each beside its lua5.4 `.expected` output: the image
/// must carry every startup cell (the QuenchCode stdlib's included), not only the VM.
const PROGRAMS: &[&str] = &["tests/lua/table_sort.lua", "tests/lua/arith_bitwise.lua"];

#[test]
fn built_image_runs_lua_programs() {
    let boot = bin_dir().join("quench-exp");
    assert!(boot.exists(), "the bootstrap {} is missing: build the workspace (cargo test --workspace)", boot.display());
    let dir = scratch();
    let image = dir.join("quench");
    let built = Command::new(env!("CARGO_BIN_EXE_qx")).arg("build").arg("-o").arg(&image).output().expect("run qx build");
    assert!(built.status.success(), "qx build failed: {}", String::from_utf8_lossy(&built.stderr));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the workspace root");
    for program in PROGRAMS {
        let lua = root.join(program);
        let run = Command::new(&image).arg(lua.file_name().expect("a file")).current_dir(lua.parent().expect("a directory")).output().expect("run the built image");
        assert_eq!(run.status.code(), Some(0), "{program}: the image exited abnormally: {:?}", run.status);
        let expected = std::fs::read_to_string(lua.with_extension("expected")).expect("the expected output");
        assert_eq!(String::from_utf8_lossy(&run.stdout), expected, "{program}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
