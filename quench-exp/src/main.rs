//! `quench-exp script.lua [args...]`: runs a Lua program as `lua5.4 script.lua args...` does,
//! with `arg[0]` the script and `arg[1..]` its arguments. A Lua error prints to stderr and
//! exits with status 1.

use ql::Vm;
use ql::lua::load::{install, load};

/// lua.c's exit status for a script that raised an error or could not be loaded.
const FAILURE: i32 = 1;

fn run(vm: &mut Vm, args: &[String]) -> Result<(), String> {
    let script = args.first().ok_or("usage: quench-exp script.lua [args...]")?;
    let src = std::fs::read(script).map_err(|e| format!("cannot open {script}: {e}"))?;
    let arg = vm.table();
    for (i, a) in args.iter().enumerate() {
        let s = vm.string(a.as_bytes());
        vm.set(arg, ql::value::Value::int(i as i64), s).expect("an integer key");
    }
    vm.set_global("arg", arg);
    install(vm)?;
    let shown = |vm: &mut Vm, e| String::from_utf8_lossy(&vm.print_value(e)).into_owned();
    let f = load(vm, &src, script).map_err(|e| shown(vm, e))?;
    vm.call(f, &[]).map(drop).map_err(|e| shown(vm, e))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut vm = Vm::new();
    let r = run(&mut vm, &args);
    vm.flush();
    if let Err(e) = r {
        eprintln!("quench-exp: {e}");
        std::process::exit(FAILURE);
    }
}
