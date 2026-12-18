//! The `io` library's output: `io.write` and `io.stdout:write`. Output is buffered and reaches
//! the process's stdout on `flush`, which the program calls at exit.

use super::args::{arg_error, number_of, type_name};
use super::{module, set_field, table_of};
use crate::lua::num::Num;
use crate::value::Value;
use crate::vm::{Args, NativeFn, Vm};
use std::cell::{Cell, RefCell};
use std::io::Write;

type Res = Result<usize, Value>;

const FUNCS: &[(&str, NativeFn)] = &[("write", write)];
const FILE_FUNCS: &[(&str, NativeFn)] = &[("write", file_write)];
/// Significant digits of a float written by `io.write` (`LUA_NUMBER_FMT` is "%.14g").
const FLOAT_DIGITS: usize = 14;
/// Floats below this decimal exponent are written in exponent form.
const FIXED_MIN_EXP: i32 = -4;
/// Buffered bytes that trigger a write to the process's stdout.
const FLUSH_AT: usize = 1 << 16;

thread_local! {
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    /// The stdout file object. It is rooted in the registry for the life of the VM, and `io.write`
    /// returns it.
    static STDOUT: Cell<Value> = const { Cell::new(Value::NIL) };
}

pub fn open(vm: &mut Vm) {
    let file = table_of(vm, FILE_FUNCS);
    vm.registry.push(file);
    STDOUT.with(|s| s.set(file));
    let io = module(vm, "io", FUNCS);
    set_field(vm, io, "stdout", file);
}

fn write(vm: &mut Vm, a: Args) -> Res {
    write_args(vm, a, 0, "io.write")?;
    let f = STDOUT.with(Cell::get);
    Ok(vm.ret(a, &[f]))
}

/// `file:write(...)`: the first argument is the file itself.
fn file_write(vm: &mut Vm, a: Args) -> Res {
    write_args(vm, a, 1, "write")?;
    let f = vm.arg(a, 0);
    Ok(vm.ret(a, &[f]))
}

/// Appends arguments `first..` to the output buffer: strings as they are, numbers as Lua writes
/// them. An argument that is neither is an error, named by its position after `first`.
fn write_args(vm: &mut Vm, a: Args, first: usize, name: &str) -> Result<(), Value> {
    for i in first..a.n {
        let v = vm.arg(a, i);
        if !OUT.with(|o| push_piece(vm, v, &mut o.borrow_mut())) {
            let msg = format!("string expected, got {}", type_name(v));
            return Err(arg_error(vm, i - first, name, &msg));
        }
    }
    if OUT.with(|o| o.borrow().len()) >= FLUSH_AT {
        flush();
    }
    Ok(())
}

/// Writes one argument's text to `out`; false when the value is neither a string nor a number.
fn push_piece(vm: &Vm, v: Value, out: &mut Vec<u8>) -> bool {
    if let Some(bytes) = vm.str_bytes(v) {
        out.extend_from_slice(bytes);
        return true;
    }
    match number_of(vm, v) {
        Some(Num::Int(i)) => out.extend_from_slice(i.to_string().as_bytes()),
        Some(Num::Float(f)) => out.extend_from_slice(g14(f).as_bytes()),
        None => return false,
    }
    true
}

/// Writes the buffered output to the process's stdout.
pub fn flush() {
    OUT.with(|o| {
        let mut o = o.borrow_mut();
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(&o);
        let _ = out.flush();
        o.clear();
    });
}

/// C's `%.14g`: exponent form when the exponent is out of range, else fixed; trailing zeros go.
pub fn g14(x: f64) -> String {
    if x.is_nan() {
        return "nan".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf" } else { "-inf" }.to_string();
    }
    let sci = format!("{:.*e}", FLOAT_DIGITS - 1, x);
    let (mantissa, exp) = sci.split_once('e').expect("a finite float formats with an exponent");
    let exp: i32 = exp.parse().expect("an exponent is an integer");
    if exp < FIXED_MIN_EXP || exp >= FLOAT_DIGITS as i32 {
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{}{:02}", trim_zeros(mantissa), sign, exp.unsigned_abs())
    } else {
        let decimals = FLOAT_DIGITS as i32 - 1 - exp;
        trim_zeros(&format!("{:.*}", decimals as usize, x)).to_string()
    }
}

fn trim_zeros(s: &str) -> &str {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { s }
}

#[cfg(test)]
mod tests {
    use super::g14;

    /// lua5.4's `LUA_NUMBER_FMT` output, `io.write` of each value.
    #[test]
    fn floats_format_as_percent_14g() {
        assert_eq!(g14(1.0), "1");
        assert_eq!(g14(-0.0), "-0");
        assert_eq!(g14(0.1), "0.1");
        assert_eq!(g14(2f64.powi(63)), "9.2233720368548e+18");
        assert_eq!(g14(1e100), "1e+100");
        assert_eq!(g14(1.1805916207174e21), "1.1805916207174e+21");
        assert_eq!(g14(0.00001), "1e-05");
        assert_eq!(g14(123456.789), "123456.789");
        assert_eq!(g14(f64::INFINITY), "inf");
    }
}
