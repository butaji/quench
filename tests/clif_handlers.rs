//! The Cranelift handler table of the clif tier: installed once for the process (this file is
//! its own test process), it runs a JavaScript program and every Lua program of `tests/lua`
//! through the handlers, as `quench-exp run --clif` does.
#![cfg(feature = "clif")]

use std::io::Write;
use std::os::fd::AsRawFd;
use std::path::Path;

use ql::Vm;
use ql::qc::mix::lua_tests::{CORPUS_DIR, corpus_programs};
use ql::value::Value;
use ql::vm::clif::install;

/// Runs `run` with the process's standard output and error in `capture`, and returns what it wrote.
fn captured(capture: &Path, run: impl FnOnce()) -> String {
    let file = std::fs::File::create(capture).expect("a capture file");
    std::io::stdout().flush().expect("flush stdout");
    // SAFETY: fds 1 and 2 are saved, pointed at the capture file for `run`, and restored after it.
    let saved = unsafe { (libc::dup(1), libc::dup(2)) };
    unsafe {
        libc::dup2(file.as_raw_fd(), 1);
        libc::dup2(file.as_raw_fd(), 2);
    }
    run();
    std::io::stdout().flush().expect("flush stdout");
    unsafe {
        libc::dup2(saved.0, 1);
        libc::dup2(saved.1, 2);
        libc::close(saved.0);
        libc::close(saved.1);
    }
    std::fs::read_to_string(capture).expect("the captured output")
}

#[test]
fn clif_handlers_run() {
    let dir = ql::root().join("qc/ops");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .expect("qc/ops")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "qc"))
        .collect();
    paths.sort();
    let sources: Vec<Vec<u8>> = paths.iter().map(|p| std::fs::read(p).expect("read op")).collect();
    let n = install(&sources).expect("install clif handlers");
    assert!(n > 0);
    let (mut vm, _) = ql::qc::mix::vm_with_mix().expect("vm_with_mix");
    ql::lib::open_all(&mut vm);
    ql::js::open(&mut vm);
    let js_srcs = ql::js::sources().expect("js sources");
    ql::js::load(&mut vm, &js_srcs).expect("load js on clif handlers");
    // Integral products stay integral unless the sign of zero requires a double.
    for (source, expected) in [
        ("1 + 6;", Value::int(7)),
        ("1 + 2 * 3;", Value::int(7)),
        ("1.5 * 3;", Value::float(4.5)),
        ("0 * 1;", Value::int(0)),
        ("-1 * 0;", Value::float(-0.0)),
        ("0 * -1;", Value::float(-0.0)),
    ] {
        let ast = ql::js::source(&mut vm, source, "clif.js").expect("parse");
        // SAFETY: `ast` was created by `vm` and remains live throughout the call.
        let res = unsafe { vm.with_roots_unchecked(&[ast], |vm| {
            ql::qc::mix::call_unchecked(vm, ql::qc::mix::project::JS_INTERP.entry, &[ast])
                .expect("run js on clif handlers")
        }) };
        assert_eq!(res, expected, "{source}");
    }
    // The compiling thread may still be reading the code of this VM's functions: it must finish
    // before the VM (and its code) is dropped.
    ql::vm::clif::settle();

    // Every Lua program of the corpus, each in a VM of its own (as `quench-exp` runs one), on the
    // same handlers: its output is the program's `.expected`. The VMs live for the process, as
    // `quench-exp`'s do.
    // Run from the corpus's directory, as its `.expected` files name the scripts (`bench/check.sh`).
    let corpus = ql::root().join(CORPUS_DIR);
    std::env::set_current_dir(&corpus).expect("the corpus directory");
    let capture = std::env::temp_dir().join(format!("clif-handlers-{}.out", std::process::id()));
    let mut failed = Vec::new();
    for script in corpus_programs().expect("Lua corpus") {
        let expected = std::fs::read_to_string(script.with_extension("expected")).expect("the expected output");
        let name = script.file_name().expect("a file").to_string_lossy().into_owned();
        let out = captured(&capture, || {
            let vm = Box::leak(Box::new(Vm::new()));
            ql::lua::load::install(vm).expect("the Lua compiler");
            if let Err(e) = ql::lua::load::run_script(vm, &[name.as_str()]) {
                eprintln!("quench-exp: {e}");
            }
            vm.flush();
        });
        if out != expected {
            failed.push(name);
        }
    }
    let _ = std::fs::remove_file(&capture);
    assert!(failed.is_empty(), "Lua programs whose output differs on the clif handlers: {failed:?}");
    ql::vm::clif::settle();
}
