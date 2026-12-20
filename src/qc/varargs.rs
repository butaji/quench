//! The vararg views as bytecode reaches them: `(nargs)`, `(get-va i)` and `(va-from i)` compile to
//! a call of one of these natives with the index (when there is one) and then all the varargs
//! (the QuenchCode emitter's rule). Native code reads the varargs in place instead (`src/bin/qx/dev/codegen/values.rs`).

use crate::value::Value;
use crate::vm::{Args, NativeFn, Vm};

/// The natives' global names: a `%` keeps them out of any program's names.
pub const COUNT: &str = "va%count";
pub const GET: &str = "va%get";
pub const FROM: &str = "va%from";

/// The index argument's offset: the varargs follow it.
const AFTER_INDEX: usize = 1;

/// The 0-based index `v` as an offset into the arguments after it; past the end when negative.
fn offset(v: Value, n: usize) -> usize {
    if v.is_int() { usize::try_from(v.as_int()).map_or(n, |i| i.saturating_add(AFTER_INDEX)) } else { n }
}

/// `(nargs)`: the count of the arguments.
fn count(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    Ok(vm.ret(a, &[Value::int(a.n as i64)]))
}

/// `(get-va i)`: vararg `i`, nil past the end.
fn get(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let args = vm.args(a);
    let v = args.first().map_or(Value::NIL, |&i| args.get(offset(i, args.len())).copied().unwrap_or(Value::NIL));
    Ok(vm.ret(a, &[v]))
}

/// `(va-from i)`: the varargs from `i` on, as the results.
fn from(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let i = vm.args(a).first().map_or(a.n, |&i| offset(i, a.n));
    Ok(vm.ret_args(a, i.min(a.n)))
}

/// The natives by name, registered with the compiler's primitives.
pub(crate) const NATIVES: &[(&str, NativeFn)] = &[(COUNT, count), (GET, get), (FROM, from)];
