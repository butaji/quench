//! The `os` library: process CPU time and wall-clock time. `os.time(t)` reads a date table and
//! converts it through the C library's `mktime`, in local time, as Lua does.

use super::args::{integer_of, type_error};
use super::module;
use crate::value::{Value, TAG_TABLE};
use crate::vm::{Args, NativeFn, Vm};
use std::ffi::{c_char, c_int, c_long};
use std::time::{SystemTime, UNIX_EPOCH};

type Res = Result<usize, Value>;

unsafe extern "C" {
    #[link_name = "clock"]
    fn c_clock() -> c_long;
    fn mktime(tm: *mut Tm) -> c_long;
}

/// POSIX `CLOCKS_PER_SEC`.
const CLOCKS_PER_SEC: f64 = 1_000_000.0;
/// `tm_year` counts years from this one.
const TM_YEAR_BASE: i64 = 1900;
/// The hour a date table without one means (`os.time` uses noon).
const DEFAULT_HOUR: i64 = 12;

const FUNCS: &[(&str, NativeFn)] = &[("clock", clock), ("time", time)];

/// `struct tm` as glibc and musl lay it out on Linux.
#[repr(C)]
struct Tm {
    sec: c_int,
    min: c_int,
    hour: c_int,
    mday: c_int,
    mon: c_int,
    year: c_int,
    wday: c_int,
    yday: c_int,
    isdst: c_int,
    gmtoff: c_long,
    zone: *const c_char,
}

pub fn open(vm: &mut Vm) {
    module(vm, "os", FUNCS);
}

fn clock(vm: &mut Vm, a: Args) -> Res {
    // SAFETY: `clock` takes no arguments and only reads the process's CPU time.
    let ticks = unsafe { c_clock() };
    Ok(vm.ret(a, &[Value::float(ticks as f64 / CLOCKS_PER_SEC)]))
}

fn time(vm: &mut Vm, a: Args) -> Res {
    let secs = if vm.arg(a, 0).is_nil() {
        now_secs()
    } else {
        let t = vm.arg(a, 0);
        if !t.is(TAG_TABLE) {
            return Err(type_error(vm, a, 0, "os.time", "table"));
        }
        date_table_secs(vm, t)?
    };
    let v = vm.int(secs);
    Ok(vm.ret(a, &[v]))
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// One field of a date table: its integer value, or `default` when absent.
fn date_field(vm: &mut Vm, t: Value, key: &str, default: Option<i64>) -> Result<i64, Value> {
    let k = vm.string(key.as_bytes());
    let v = vm.get(t, k);
    if v.is_nil() {
        return match default {
            Some(d) => Ok(d),
            None => Err(vm.string(format!("field '{key}' missing in date table").as_bytes())),
        };
    }
    match integer_of(vm, v) {
        Some(n) => Ok(n),
        None => Err(vm.string(format!("field '{key}' is not an integer").as_bytes())),
    }
}

/// The seconds since the epoch of the local date `t` describes (`os.time` with a table).
fn date_table_secs(vm: &mut Vm, t: Value) -> Result<i64, Value> {
    let year = date_field(vm, t, "year", None)?;
    let month = date_field(vm, t, "month", None)?;
    let day = date_field(vm, t, "day", None)?;
    let hour = date_field(vm, t, "hour", Some(DEFAULT_HOUR))?;
    let min = date_field(vm, t, "min", Some(0))?;
    let sec = date_field(vm, t, "sec", Some(0))?;
    let mut tm = Tm {
        sec: sec as c_int,
        min: min as c_int,
        hour: hour as c_int,
        mday: day as c_int,
        mon: (month - 1) as c_int,
        year: (year - TM_YEAR_BASE) as c_int,
        wday: 0,
        yday: 0,
        isdst: -1,
        gmtoff: 0,
        zone: std::ptr::null(),
    };
    // SAFETY: `tm` is a live, fully initialized `struct tm` for the duration of the call.
    let secs = unsafe { mktime(&mut tm) };
    if secs == -1 {
        return Err(vm.string(b"time result cannot be represented in this installation"));
    }
    Ok(secs as i64)
}
