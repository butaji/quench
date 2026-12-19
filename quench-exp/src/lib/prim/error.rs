//! Raising a library's errors: `luaL_argerror`, `luaL_typeerror` and `luaL_error`, positioned at
//! the Lua caller. The message text is built here; when to raise is the library's.

use super::{Res, arg, int};
use crate::value::Value;
use crate::vm::Vm;

fn text(vm: &Vm, a: &[Value], i: usize) -> String {
    String::from_utf8_lossy(vm.str_bytes(arg(a, i)).unwrap_or(&[])).into_owned()
}

/// `(arg-error i f msg)`: "bad argument #i+1 to 'f' (msg)" for the 0-based argument `i`.
pub fn arg_error(vm: &mut Vm, a: &[Value]) -> Res {
    let (i, f, msg) = (int(vm, a, 0) as usize, text(vm, a, 1), text(vm, a, 2));
    Err(crate::lib::arg_error(vm, i, &f, &msg))
}

/// `(lib-error msg)`: `msg` with the caller's position.
pub fn lib_error(vm: &mut Vm, a: &[Value]) -> Res {
    let msg = text(vm, a, 0);
    Err(crate::lib::lib_error(vm, &msg))
}
