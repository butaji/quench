//! Every AWFY program, compiled by the Lua compiler in QuenchCode, prints its expected output
//! (iterations, inner iterations and scale 1; CD verifies no result for 1 aircraft, so it flies 2,
//! as lua5.4 needs too).

use super::load::{install, load};
use crate::value::Value;
use crate::vm::Vm;

/// Runs bench/awfy/`name`.lua with arguments 1 1 1: its output, or the error.
/// The smallest inner iteration count CD verifies.
const CD_INNER: &[u8] = b"2";

fn run_awfy(name: &str) -> Result<String, String> {
    let inner: &[u8] = if name == "cd" { CD_INNER } else { b"1" };
    run_file(&format!("{}/bench/awfy/{name}.lua", env!("CARGO_MANIFEST_DIR")), name, inner)
}

fn run_file(path: &str, name: &str, inner: &[u8]) -> Result<String, String> {
    let src = std::fs::read(&path).map_err(|e| e.to_string())?;
    let mut vm = Vm::new();
    let arg = vm.table();
    for (i, a) in [b"1".as_slice(), inner, b"1"].into_iter().enumerate() {
        let a = vm.string(a);
        vm.set(arg, Value::int(i as i64 + 1), a).expect("an integer key");
    }
    vm.set_global("arg", arg);
    install(&mut vm)?;
    let shown = |vm: &mut Vm, e: Value| String::from_utf8_lossy(&vm.print_value(e)).into_owned();
    let f = load(&mut vm, &src, &format!("{name}.lua")).map_err(|e| shown(&mut vm, e))?;
    let r = vm.call(f, &[]).map_err(|e| shown(&mut vm, e));
    let out = String::from_utf8_lossy(&vm.out).into_owned();
    r.map(|_| out.clone()).map_err(|e| format!("{e}\n--- output ---\n{out}"))
}

#[test]
fn awfy_programs_print_their_expected_output() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.unwrap().path().file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names.dedup();
    let failures: Vec<String> = crate::parallel::map(&names, |name| {
        let want = std::fs::read_to_string(format!("{dir}/{name}.expected")).unwrap();
        match run_awfy(name) {
            Ok(got) if got == want => None,
            Ok(got) => Some(format!("{name}: got {got:?}, want {want:?}")),
            Err(e) => Some(format!("{name}: {e}")),
        }
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Runs the file QL_PROBE names, for debugging.
#[test]
fn probe_file() {
    if let Ok(path) = std::env::var("QL_PROBE") {
        eprintln!("{:?}", run_file(&path, "probe", b"1"));
    }
}
