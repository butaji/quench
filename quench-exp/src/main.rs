//! `quench-exp script.lua [args...]`: runs a Lua program as `lua5.4 script.lua args...` does,
//! with `arg[0]` the script and `arg[1..]` its arguments. A Lua error prints to stderr and
//! exits with status 1.

use ql::Vm;
use ql::lua::load::{install, run_script};

/// lua.c's exit status for a script that raised an error or could not be loaded.
const FAILURE: i32 = 1;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut vm = Vm::new();
    let r = install(&mut vm).and_then(|()| run_script(&mut vm, &args));
    vm.flush();
    #[cfg(feature = "prof")]
    ql::vm::prof::report();
    // The process exit frees the heap at once; dropping it object by object costs as much as
    // compiling the program (json.lua: 3.8M Ir).
    std::mem::forget(vm);
    if let Err(e) = r {
        eprintln!("quench-exp: {e}");
        std::process::exit(FAILURE);
    }
}
