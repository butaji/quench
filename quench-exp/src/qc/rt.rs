//! What natively compiled QuenchCode (`qc_macro::qc_program!`) calls into: the core's semantics
//! with their common cases inline (integer arithmetic and comparisons, tables without
//! metatables), closures, cells, globals and calls out to the VM.
//!
//! Natively compiled code holds values in Rust locals, which the collector does not see. A
//! collection runs only inside a VM call, so `call_out`, the one way such code calls into the VM,
//! holds collection off for the call's duration.

use std::cell::{Cell, UnsafeCell};

use crate::heap::table::Table;
use crate::value::{INT_MAX, INT_MIN, TAG_STR, TAG_TABLE, Value};
use crate::vm::site::Site;
use crate::vm::{Arith, Args, N, NativeFn, Vm, cached_get, cached_set};

pub type R = Result<Value, Value>;

/// The first array index: closures and cells are tables, 1-based like every list.
const FIRST: i64 = 1;
/// A closure table's slot of its function index.
const CLOSURE_ID: i64 = 1;
/// The metamethod that makes closures callable.
const CALL_EVENT: &[u8] = b"__call";
const LEN_EVENT: &str = "__len";

#[inline(always)]
pub fn arg(a: &[Value], i: usize) -> Value {
    a.get(i).copied().unwrap_or(Value::NIL)
}

/// The arguments of a `__call`, every value after the callee, up to the `N` a callee can take
/// (extra arguments are dropped, as a Lua function drops them): the array and their count.
#[inline(always)]
pub fn call_args<const N: usize>(vm: &mut Vm, a: Args) -> ([Value; N], usize) {
    let mut args = [Value::NIL; N];
    let n = a.n.saturating_sub(1).min(N);
    for (i, v) in args[..n].iter_mut().enumerate() {
        *v = vm.arg(a, i + 1);
    }
    (args, n)
}

fn error(vm: &mut Vm, msg: &str) -> Value {
    vm.string(msg.as_bytes())
}

#[inline(always)]
pub fn global(vm: &mut Vm, key: Value) -> Value {
    let g = vm.globals();
    vm.get(g, key)
}

pub fn set_global(vm: &mut Vm, key: Value, v: Value) -> Result<(), Value> {
    let g = vm.globals();
    vm.set(g, key, v)
}

#[inline(always)]
pub fn arith(vm: &mut Vm, op: Arith, a: Value, b: Value) -> R {
    if Value::both_int(a, b) {
        let (x, y) = (a.as_int(), b.as_int());
        let r = match op {
            Arith::Add => Some(x + y),
            Arith::Sub => Some(x - y),
            Arith::Mul => x.checked_mul(y),
            _ => None,
        };
        if let Some(r) = r.filter(|&r| Value::int_fits(r)) {
            return Ok(Value::int(r));
        }
    }
    vm.arith_value(op, a, b)
}

#[inline(always)]
pub fn lt(vm: &mut Vm, a: Value, b: Value) -> Result<bool, Value> {
    if Value::both_int(a, b) { Ok(a.as_int() < b.as_int()) } else { vm.less_than(a, b) }
}

#[inline(always)]
pub fn le(vm: &mut Vm, a: Value, b: Value) -> Result<bool, Value> {
    if Value::both_int(a, b) { Ok(a.as_int() <= b.as_int()) } else { vm.less_equal(a, b) }
}

#[inline(always)]
pub fn eq(vm: &mut Vm, a: Value, b: Value) -> Result<bool, Value> {
    if Value::both_int(a, b) || a.tag() == TAG_STR { Ok(a == b) } else { vm.equal_value(a, b) }
}

/// `t[k]`: a raw read when the table has the key or no metatable, else Lua's `__index`.
#[inline(always)]
pub fn get(vm: &mut Vm, t: Value, k: Value) -> R {
    if let Some(v) = array_item(t, k) {
        return Ok(v);
    }
    if t.is(TAG_TABLE) {
        let v = vm.get(t, k);
        if !v.is_nil() || vm.get_metatable(t).is_nil() {
            return Ok(v);
        }
    }
    vm.index_value(t, k)
}

/// The array item `t[k]` when `t` is a table and `k` an integer naming a present item: the answer
/// with or without a metatable, as `__index` only answers absent keys.
#[inline(always)]
fn array_item(t: Value, k: Value) -> Option<Value> {
    array_slot(t, k).map(|s| *s)
}

/// The slot of the present array item `t[k]`, which a store overwrites without `__newindex`.
#[inline(always)]
fn array_slot<'t>(t: Value, k: Value) -> Option<&'t mut Value> {
    if !(t.is(TAG_TABLE) && k.is_int()) {
        return None;
    }
    // SAFETY: a table value references a live table; natively compiled code holds no other
    // reference into it across this access.
    let arr = unsafe { &mut (*t.as_ptr::<Table>()).arr };
    arr.get_mut((k.as_int() as usize).wrapping_sub(1)).filter(|v| !v.is_nil())
}

/// A program's inline-cache sites, one per constant-key field access: permanent, like the
/// program's functions (tables watching a site hold its address).
pub fn sites(n: usize) -> *mut Site {
    Box::leak((0..n).map(|_| Site::EMPTY).collect::<Box<[Site]>>()).as_mut_ptr()
}

#[inline(always)]
pub fn site(sites: *mut Site, i: usize) -> *mut Site {
    sites.wrapping_add(i)
}

/// `t.key` for a constant string `key`, cached at site `s` as the `GetField` instruction is.
#[inline(always)]
pub fn get_field(vm: &mut Vm, t: Value, key: Value, s: *mut Site) -> R {
    match cached_get(t, s) {
        Some(v) => Ok(v),
        None => vm.index_str(t, key.as_ptr(), s).map_err(|()| vm.err),
    }
}

/// `t.key = v` for a constant string `key`, cached at site `s` as the `SetField` instruction is.
#[inline(always)]
pub fn put_field(vm: &mut Vm, t: Value, key: Value, v: Value, s: *mut Site) -> Result<(), Value> {
    if cached_set(vm, t, s, v) {
        return Ok(());
    }
    vm.set_field(t, key.as_ptr(), v, s).map_err(|()| vm.err)
}

#[inline(always)]
pub fn put(vm: &mut Vm, t: Value, k: Value, v: Value) -> Result<(), Value> {
    if let Some(slot) = array_slot(t, k)
        && !v.is_nil()
    {
        *slot = v;
        return Ok(());
    }
    if t.is(TAG_TABLE) && vm.get_metatable(t).is_nil() { vm.set(t, k, v) } else { vm.newindex_value(t, k, v) }
}

pub fn len(vm: &mut Vm, v: Value) -> R {
    if let Some(n) = vm.raw_len(v)
        && (v.is(TAG_STR) || vm.get_metatable(v).is_nil())
    {
        return Ok(Value::int(n as i64));
    }
    let h = vm.metafield(v, LEN_EVENT);
    if h.is_nil() {
        return Err(error(vm, "attempt to get length of a non-table value"));
    }
    call_out(vm, h, &[v, v])
}

pub fn concat(vm: &mut Vm, vs: &[Value]) -> R {
    vm.concat_values(vs)
}

#[inline(always)]
pub fn table(vm: &mut Vm) -> Value {
    vm.table()
}

/// A table of `items` from 1 (raw sets on a fresh table cannot fail).
pub fn list(vm: &mut Vm, items: &[Value]) -> Value {
    let t = vm.table_with(items.len(), 0);
    for (i, &v) in items.iter().enumerate() {
        let _ = vm.set(t, Value::int(FIRST + i as i64), v);
    }
    t
}

/// A cell: a shared, assignable binding (captured and assigned).
pub fn cell(vm: &mut Vm, v: Value) -> Value {
    list(vm, &[v])
}

#[inline(always)]
pub fn cell_get(vm: &mut Vm, c: Value) -> Value {
    vm.get(c, Value::int(FIRST))
}

#[inline(always)]
pub fn cell_set(vm: &mut Vm, c: Value, v: Value) {
    let _ = vm.set(c, Value::int(FIRST), v);
}

/// Slot `slot` of a closure's environment.
#[inline(always)]
pub fn env(vm: &mut Vm, env: Value, slot: usize) -> Value {
    vm.get(env, Value::int(slot as i64))
}

/// A flat closure: function `id` with its captured cells and values, callable through `meta`.
pub fn closure(vm: &mut Vm, meta: Value, id: usize, caps: &[Value]) -> Value {
    let t = vm.table_with(caps.len() + 1, 0);
    let _ = vm.set(t, Value::int(CLOSURE_ID), Value::int(id as i64));
    for (i, &c) in caps.iter().enumerate() {
        let _ = vm.set(t, Value::int(CLOSURE_ID + 1 + i as i64), c);
    }
    vm.set_metatable(t, meta);
    t
}

/// The function index of `f` when it is one of the program's closures (its metatable is `meta`).
#[inline(always)]
pub fn closure_id(vm: &mut Vm, meta: Value, f: Value) -> Option<usize> {
    (f.is(TAG_TABLE) && vm.get_metatable(f) == meta).then(|| vm.get(f, Value::int(CLOSURE_ID)).as_int() as usize)
}

/// The metatable of a program's closures, rooted: `__call` is the program's dispatch native.
pub fn closure_meta(vm: &mut Vm, call: NativeFn) -> R {
    let m = vm.table();
    vm.registry.push(m);
    let f = vm.native(call);
    let key = vm.string(CALL_EVENT);
    vm.set(m, key, f)?;
    Ok(m)
}

/// Calls `f` in the VM (bytecode, a native, anything callable) with collection held off: its
/// first result.
pub fn call_out(vm: &mut Vm, f: Value, args: &[Value]) -> R {
    let held = std::mem::replace(&mut vm.heap.threshold, usize::MAX);
    let r = vm.call_with(f, args, |out| out.first().copied().unwrap_or(Value::NIL));
    vm.heap.threshold = held;
    r
}

/// Lua 5.4's generic `for`: each step calls `f(s, ctl)`; a nil first result ends the loop, else
/// it becomes the control and the results (padded with nil to `n`) bind the loop's names.
pub struct ForIn<const NAMES: usize> {
    f: Value,
    s: Value,
    ctl: Value,
}

impl<const NAMES: usize> ForIn<NAMES> {
    pub fn new(f: Value, s: Value, ctl: Value) -> ForIn<NAMES> {
        ForIn { f, s, ctl }
    }

    /// The next step's `NAMES` names, read in place from the call's results.
    pub fn step(&mut self, vm: &mut Vm) -> Result<Option<[Value; NAMES]>, Value> {
        let held = std::mem::replace(&mut vm.heap.threshold, usize::MAX);
        let r = vm.call_with(self.f, &[self.s, self.ctl], |out| {
            let mut xs = [Value::NIL; NAMES];
            let n = out.len().min(NAMES);
            xs[..n].copy_from_slice(&out[..n]);
            xs
        });
        vm.heap.threshold = held;
        let xs = r?;
        if xs[0].is_nil() {
            return Ok(None);
        }
        self.ctl = xs[0];
        Ok(Some(xs))
    }
}

/// Lua 5.4's numeric `for`: an integer loop when start and step are integers, else a float loop.
pub enum ForLoop {
    Int { next: i64, left: u64, step: i64 },
    Float { next: f64, limit: f64, step: f64 },
}

impl ForLoop {
    pub fn new(vm: &mut Vm, start: Value, limit: Value, step: Value) -> Result<ForLoop, Value> {
        let number = |v| Vm::number(v);
        let (Some(s), Some(l), Some(st)) = (number(start), number(limit), number(step)) else {
            return Err(error(vm, "'for' values must be numbers"));
        };
        if matches!(st, N::I(0)) {
            return Err(error(vm, "'for' step is zero"));
        }
        Ok(match (s, st) {
            (N::I(s), N::I(st)) => {
                let l = int_limit(l, st).clamp(INT_MIN, INT_MAX);
                let span = if st > 0 { i128::from(l) - i128::from(s) } else { i128::from(s) - i128::from(l) };
                let left = if span < 0 { 0 } else { (span / i128::from(st).abs()) as u64 + 1 };
                ForLoop::Int { next: s, left, step: st }
            }
            _ => ForLoop::Float { next: s.float(), limit: l.float(), step: st.float() },
        })
    }
}

/// An integer loop's limit: a float limit floored (counting up) or ceiled (counting down).
fn int_limit(l: N, step: i64) -> i64 {
    match l {
        N::I(l) => l,
        N::F(f) if step > 0 => f.floor().clamp(i64::MIN as f64, i64::MAX as f64) as i64,
        N::F(f) => f.ceil().clamp(i64::MIN as f64, i64::MAX as f64) as i64,
    }
}

impl Iterator for ForLoop {
    type Item = Value;

    #[inline(always)]
    fn next(&mut self) -> Option<Value> {
        match self {
            ForLoop::Int { next, left, step } => {
                (*left > 0).then(|| {
                    let v = Value::int(*next);
                    *left -= 1;
                    *next = next.wrapping_add(*step);
                    v
                })
            }
            ForLoop::Float { next, limit, step } => {
                let go = if *step > 0.0 { *next <= *limit } else { *next >= *limit };
                go.then(|| {
                    let v = Value::float(*next);
                    *next += *step;
                    v
                })
            }
        }
    }
}

/// The values of a multi-valued return of natively compiled code: `n` of them, or `ONE` when the
/// last function to return returned one value (the Rust result itself). A multi-valued return
/// (`return a b`, `return*`, a tail call to such a function) fills it; the caller of a call
/// whose values it takes one of resets it; the consumers of all values read it at once.
pub struct Results {
    vals: UnsafeCell<Vec<Value>>,
    n: Cell<usize>,
}

/// `Results::n` when the last return was a single value.
const ONE: usize = usize::MAX;

impl Results {
    pub const fn new() -> Results {
        Results { vals: UnsafeCell::new(Vec::new()), n: Cell::new(ONE) }
    }

    /// The buffer. SAFETY: callers hold no other reference into it (each function below takes
    /// and drops its own, and no buffer reference outlives the call).
    #[allow(clippy::mut_from_ref)]
    fn buf(&self) -> &mut Vec<Value> {
        // SAFETY: as documented; the program runs on one thread.
        unsafe { &mut *self.vals.get() }
    }

    /// Fills the buffer with `fixed` followed by the current values (`first` when single).
    fn fill_with(&self, fixed: &[Value], first: Value) -> &mut Vec<Value> {
        let n = self.n.get();
        let buf = self.buf();
        if n == ONE {
            buf.clear();
            buf.push(first);
        } else {
            buf.truncate(n);
        }
        buf.splice(0..0, fixed.iter().copied());
        buf
    }
}

impl Default for Results {
    fn default() -> Results {
        Results::new()
    }
}

/// After a call whose single value is taken: later readers see one value.
#[inline(always)]
pub fn one(r: &Results) {
    r.n.set(ONE);
}

/// Returns `vals`: the first (nil when none), with all of them in `r`.
pub fn set(r: &Results, vals: &[Value]) -> Value {
    let buf = r.buf();
    buf.clear();
    buf.extend_from_slice(vals);
    r.n.set(vals.len());
    vals.first().copied().unwrap_or(Value::NIL)
}

/// Returns `fixed` followed by all the values of the call that returned `first`.
pub fn set_with(r: &Results, fixed: &[Value], first: Value) -> Value {
    let buf = r.fill_with(fixed, first);
    r.n.set(buf.len());
    buf.first().copied().unwrap_or(Value::NIL)
}

/// The first `N` of `fixed` followed by the values of the call that returned `first`, padded
/// with nil.
pub fn fill<const N: usize>(r: &Results, fixed: &[Value], first: Value) -> [Value; N] {
    let mut out = [Value::NIL; N];
    let buf = r.fill_with(fixed, first);
    let n = buf.len().min(N);
    out[..n].copy_from_slice(&buf[..n]);
    r.n.set(ONE);
    out
}

/// `fixed` followed by the values of the call that returned `first`: a call's arguments.
pub fn gather(r: &Results, fixed: &[Value], first: Value) -> Vec<Value> {
    let out = r.fill_with(fixed, first).clone();
    r.n.set(ONE);
    out
}

/// The list of `fixed` followed by the values of the call that returned `first`.
pub fn list_all(vm: &mut Vm, r: &Results, fixed: &[Value], first: Value) -> Value {
    let buf = r.fill_with(fixed, first);
    let t = list(vm, buf);
    r.n.set(ONE);
    t
}

/// A program closure's results for the VM: all of them when its return was multi-valued.
pub fn ret(vm: &mut Vm, a: Args, r: &Results, first: Value) -> usize {
    let n = r.n.replace(ONE);
    if n == ONE { vm.ret(a, &[first]) } else { vm.ret(a, &r.buf()[..n]) }
}

/// A call into the VM whose results all count (a tail call or a consumer of all values).
pub fn call_out_all(vm: &mut Vm, r: &Results, f: Value, args: &[Value]) -> R {
    let held = std::mem::replace(&mut vm.heap.threshold, usize::MAX);
    let out = vm.call_with(f, args, |out| match out {
        [v] => {
            one(r);
            *v
        }
        _ => set(r, out),
    });
    vm.heap.threshold = held;
    out
}

/// A vararg function's varargs as the VM passes them: after its fixed parameters.
#[inline(always)]
pub fn varargs(a: &[Value], fixed: usize) -> &[Value] {
    a.get(fixed..).unwrap_or(&[])
}

/// The arguments of a `__call` to a vararg program: all of them.
pub fn call_args_all(vm: &mut Vm, a: Args) -> (Vec<Value>, usize) {
    let v: Vec<Value> = (1..a.n).map(|i| vm.arg(a, i)).collect();
    let n = v.len();
    (v, n)
}
