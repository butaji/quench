//! The Cranelift handler table of the clif tier: installed once for the process (this file is
//! its own test process), it runs a JavaScript program through the handlers.
#![cfg(feature = "clif")]

use ql::value::Value;
use ql::vm::clif::install;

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
    let ast = ql::js::source(&mut vm, "1 + 2 * 3;", "clif.js").expect("parse");
    let res = vm.with_roots(&[ast], |vm| {
        ql::qc::mix::call(vm, ql::qc::mix::project::JS_INTERP.entry, &[ast]).expect("run js on clif handlers")
    });
    assert_eq!(res, Value::int(7));
    // The compiling thread may still be reading the code of this VM's functions: it must finish
    // before the VM (and its code) is dropped.
    ql::vm::clif::settle();
}
