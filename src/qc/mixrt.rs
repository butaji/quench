//! What mix's subject language needs beyond QuenchCode when a subject program runs unspecialized:
//! globals by a computed name (`global-get`, `global-set!`) and escapes (`with-return`,
//! `with-break`, `with-goto`, `throw`). Specialized, mix turns each into a residual global access,
//! `return`, `break` or `goto`; here an escape is an error value that its `with-` frame recognizes
//! by its token.

use std::cell::Cell;

use crate::value::Value;
use crate::vm::{Args, NativeFn, Vm};

pub(crate) const NATIVES: &[(&str, NativeFn)] = &[
    ("global-get", global_get),
    ("global-set!", global_set),
    ("with-return", with_escape),
    ("with-break", with_escape),
    ("with-goto", with_escape),
    ("throw", throw),
];

/// The thrown error value: `{token, values...}`, its count at `COUNT`.
const TOKEN: i64 = 1;
const COUNT: &str = "n";

thread_local! {
    static TOKENS: Cell<i64> = const { Cell::new(0) };
}

pub fn register(vm: &mut Vm) {
    for &(name, f) in NATIVES {
        vm.register_native(name, f);
    }
}

fn name(vm: &mut Vm, a: Args) -> Result<String, Value> {
    let n = vm.arg(a, 0);
    vm.str_bytes(n).map(|b| String::from_utf8_lossy(b).into_owned()).ok_or_else(|| vm.string(b"mix: a global's name is a string"))
}

fn global_get(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let n = name(vm, a)?;
    let v = vm.get_global(&n);
    Ok(vm.ret(a, &[v]))
}

fn global_set(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let v = vm.arg(a, 1);
    let n = name(vm, a)?;
    vm.set_global(&n, v);
    Ok(0)
}

/// `(with-return f)` / `(with-break f)` / `(with-goto f)`: `f` called with a fresh escape; a `throw` to it ends the
/// call with the thrown values.
fn with_escape(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let f = vm.arg(a, 0);
    let token = Value::int(TOKENS.with(|t| {
        t.set(t.get() + 1);
        t.get()
    }));
    match vm.call(f, &[token]) {
        Ok(r) => Ok(vm.ret(a, &r)),
        Err(e) if vm.get(e, Value::int(TOKEN)) == token => {
            let key = vm.string(COUNT.as_bytes());
            let n = vm.get(e, key).as_int();
            let vals: Vec<Value> = (1..=n).map(|i| vm.get(e, Value::int(TOKEN + i))).collect();
            Ok(vm.ret(a, &vals))
        }
        Err(e) => Err(e),
    }
}

/// `(throw k v...)`: escapes to `k`'s `with-` frame with the values.
fn throw(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let e = vm.table();
    for i in 0..a.n {
        let v = vm.arg(a, i);
        vm.set(e, Value::int(TOKEN + i as i64), v)?;
    }
    let key = vm.string(COUNT.as_bytes());
    vm.set(e, key, Value::int(a.n as i64 - 1))?;
    Err(e)
}
