//! `qx build` writes one runtime image for QuenchCode, Lua, and JavaScript.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A scratch directory for this test's files, empty.
fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qx-image-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

/// The Lua programs the built image runs, each beside its lua5.4 `.expected` output.
const PROGRAMS: &[&str] = &["tests/lua/table_sort.lua", "tests/lua/arith_bitwise.lua"];

#[test]
fn built_image_runs_qc_lua_and_javascript() {
    let boot = Path::new(env!("CARGO_BIN_EXE_qx")).parent().expect("qx has a directory").join("quench-exp");
    assert!(boot.exists(), "the bootstrap {} is missing: build the workspace (cargo test --workspace)", boot.display());
    let dir = scratch();
    let image = dir.join("quench");
    let built = Command::new(env!("CARGO_BIN_EXE_qx")).arg("build").arg("-o").arg(&image).output().expect("run qx build");
    assert!(built.status.success(), "qx build failed: {}", String::from_utf8_lossy(&built.stderr));

    let image_mode = Command::new(&image).arg("--image").current_dir(&dir).output().expect("probe image mode");
    assert!(!image_mode.status.success(), "shipped image accepted --image mode");
    assert!(String::from_utf8_lossy(&image_mode.stderr).contains("usage:"), "unexpected --image diagnostic: {}", String::from_utf8_lossy(&image_mode.stderr));

    for program in PROGRAMS {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(program);
        let lua = dir.join(source.file_name().expect("a file"));
        std::fs::copy(&source, &lua).expect("copy Lua fixture into scratch directory");
        let expected = std::fs::read_to_string(source.with_extension("expected")).expect("the expected output");
        let run = Command::new(&image).arg(lua.file_name().expect("a file")).current_dir(&dir).output().expect("run Lua on the built image");
        assert_eq!(run.status.code(), Some(0), "{program}: the image exited abnormally: {:?}: {}", run.status, String::from_utf8_lossy(&run.stderr));
        assert_eq!(String::from_utf8_lossy(&run.stdout), expected, "{program}");
    }

    let qc = dir.join("script.qc");
    std::fs::write(&qc, "(+ 20 22)\n").expect("write QuenchCode");
    let run_qc = Command::new(&image).arg("script.qc").current_dir(&dir).output().expect("run QuenchCode on the built image");
    assert_eq!(run_qc.status.code(), Some(0), "QC image exited abnormally: {:?}: {}", run_qc.status, String::from_utf8_lossy(&run_qc.stderr));
    assert_eq!(String::from_utf8_lossy(&run_qc.stdout), "42\n");

    let js = dir.join("script.js");
    // A super getter must see the instance, including when used as a callee.
    std::fs::write(&js, r#"
        class A { get m() { let n = this.x; return function() { return n + this.x; }; } }
        class B extends A { run() { this.x = 4; return super.m(); } }
        async function* g() {
            using resource = { [Symbol.dispose]() { throw 7; } };
            yield 1;
        }
        const it = g();
        it.next().then(() => it.throw(5)).catch(e => console.log('cleanup', e.error, e.suppressed));
        console.log('hello from image', new B().run());
        console.assert({}, { toString() { throw 1; } });
        console.assert();
        console.assert(0, 'count', 3);
    "#).expect("write JavaScript");
    for args in [&["script.js"][..], &["--no-jit", "script.js"][..]] {
        let run = Command::new(&image).args(args).current_dir(&dir).output().expect("run JavaScript on the built image");
        assert_eq!(run.status.code(), Some(0), "JS {:?} exited abnormally: {:?}: {}", args, run.status, String::from_utf8_lossy(&run.stderr));
        assert_eq!(String::from_utf8_lossy(&run.stdout), "hello from image 8\nAssertion failed\nAssertion failed: count 3\ncleanup 7 5\n");
    }

    // The script's promise reactions run after it, and an uncaught error prints its name and message.
    std::fs::write(&js, "Promise.resolve(5).then(v => console.log('then', v)); console.log('sync');\n").expect("write promise JavaScript");
    let promise = Command::new(&image).arg("script.js").current_dir(&dir).output().expect("run promise JavaScript on the built image");
    assert_eq!(String::from_utf8_lossy(&promise.stdout), "sync\nthen 5\n");
    std::fs::write(&js, "throw new RangeError('bad');\n").expect("write throwing JavaScript");
    let thrown = Command::new(&image).arg("script.js").current_dir(&dir).output().expect("run throwing JavaScript on the built image");
    assert_eq!(thrown.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&thrown.stderr).contains("RangeError: bad"), "{}", String::from_utf8_lossy(&thrown.stderr));

    std::fs::write(&js, "const = ;\n").expect("write invalid JavaScript");
    let invalid = Command::new(&image).arg("script.js").current_dir(&dir).output().expect("run invalid JavaScript");
    assert!(!invalid.status.success(), "JS image accepted invalid source");
    let diagnostic = String::from_utf8_lossy(&invalid.stderr);
    assert!(diagnostic.contains("script.js:"), "expected a parse error, got: {diagnostic}");

    let _ = std::fs::remove_dir_all(&dir);
}
