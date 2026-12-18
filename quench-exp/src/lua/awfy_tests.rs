//! Every AWFY program, compiled by the Lua compiler in QuenchCode, prints its expected output
//! (iterations, inner iterations and scale 1; CD verifies no result for 1 aircraft, so it flies 2,
//! as lua5.4 needs too). `math` and `io.stdout` are stand-ins until the
//! math/io library lane merges.

use super::load::{install, load};
use crate::value::Value;
use crate::vm::{Args, N, Vm};

fn number(vm: &Vm, a: Args, i: usize) -> f64 {
    Vm::number(vm.arg(a, i)).map_or(f64::NAN, N::float)
}

fn float_fn(vm: &mut Vm, a: Args, f: fn(f64) -> f64) -> Result<usize, Value> {
    let x = f(number(vm, a, 0));
    Ok(vm.ret(a, &[Value::float(x)]))
}

fn floor(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let v = match Vm::number(vm.arg(a, 0)) {
        Some(N::I(i)) => Value::int(i),
        _ => {
            let f = number(vm, a, 0).floor();
            vm.int(f as i64)
        }
    };
    Ok(vm.ret(a, &[v]))
}

fn max(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let mut best = vm.arg(a, 0);
    for i in 1..a.n {
        let v = vm.arg(a, i);
        if vm.less_than(best, v)? {
            best = v;
        }
    }
    Ok(vm.ret(a, &[best]))
}

fn abs(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let v = match Vm::number(vm.arg(a, 0)) {
        Some(N::I(i)) => vm.int(i.wrapping_abs()),
        _ => Value::float(number(vm, a, 0).abs()),
    };
    Ok(vm.ret(a, &[v]))
}

fn write(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    for i in 1..a.n {
        let s = vm.print_value(vm.arg(a, i));
        vm.write(&s);
    }
    let f = vm.arg(a, 0);
    Ok(vm.ret(a, &[f]))
}

fn stand_ins(vm: &mut Vm) {
    let math = vm.table();
    let fns: [(&str, crate::vm::NativeFn); 6] = [
        ("floor", floor),
        ("max", max),
        ("abs", abs),
        ("sqrt", |vm, a| float_fn(vm, a, f64::sqrt)),
        ("sin", |vm, a| float_fn(vm, a, f64::sin)),
        ("cos", |vm, a| float_fn(vm, a, f64::cos)),
    ];
    for (name, f) in fns {
        crate::lib::set_field_fn(vm, math, name, f);
    }
    vm.set_global("math", math);
    let (io, stdout) = (vm.table(), vm.table());
    crate::lib::set_field_fn(vm, stdout, "write", write);
    let k = vm.string(b"stdout");
    vm.set(io, k, stdout).expect("a string key");
    vm.set_global("io", io);
}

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
    crate::lib::open_all(&mut vm);
    stand_ins(&mut vm);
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
    let mut failures = Vec::new();
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.unwrap().path().file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names.dedup();
    for name in names {
        let want = std::fs::read_to_string(format!("{dir}/{name}.expected")).unwrap();
        match run_awfy(&name) {
            Ok(got) if got == want => {}
            Ok(got) => failures.push(format!("{name}: got {got:?}, want {want:?}")),
            Err(e) => failures.push(format!("{name}: {e}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Runs the file QL_PROBE names, for debugging.
#[test]
fn probe_file() {
    if let Ok(path) = std::env::var("QL_PROBE") {
        eprintln!("{:?}", run_file(&path, "probe", b"1"));
    }
}
