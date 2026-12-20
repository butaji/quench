//! What natively compiled QuenchCode (`qc_macro::qc_program!`) calls into: the core's semantics
//! with their common cases inline (integer arithmetic and comparisons, tables without
//! metatables), closures, cells, globals and calls out to the VM.
//!
//! Natively compiled code holds values in Rust locals, which the collector does not see. A
//! collection runs only inside a VM call, so `call_out`, the one way such code calls into the VM,
//! holds collection off for the call's duration.

use std::cell::{Cell, UnsafeCell};

use crate::heap::table::Table;
use crate::value::{FIRST, INT_MAX, INT_MIN, TAG_TABLE, Value};
use crate::vm::site::Site;
use crate::vm::{Args, N, NativeFn, Vm};

pub type R = Result<Value, Value>;

/// A closure table's slot of its function index.
const CLOSURE_ID: i64 = 1;
/// The metamethod that makes closures callable.
const CALL_EVENT: &[u8] = b"__call";

#[inline(always)]
pub fn arg(a: &[Value], i: usize) -> Value {
    a.get(i).copied().unwrap_or(Value::NIL)
}

/// A native's arguments in place, not borrowing the VM: they stay put for the native's whole run
/// (`Vm::args`) and generated code only reads them.
#[inline(always)]
pub fn stack_args<'a>(vm: &Vm, a: Args) -> &'a [Value] {
    // SAFETY: the slots outlive the native's run, which is the reference's whole use.
    unsafe { &*std::ptr::from_ref(vm.args(a)) }
}

fn error(vm: &mut Vm, msg: &str) -> Value {
    vm.string(msg.as_bytes())
}

/// A native function value over `f`, as QuenchCode's `native-fn` names it.
pub fn native(vm: &mut Vm, f: NativeFn) -> Value {
    vm.native(f)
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

pub fn concat(vm: &mut Vm, vs: &[Value]) -> R {
    vm.concat_values(vs)
}

#[inline(always)]
pub fn table(vm: &mut Vm) -> Value {
    if let Some(records) = &mut vm.host.records { return records.push(&[]); }
    vm.table()
}

/// A table of `items` from 1, by raw integer-key sets (a hole stays a hole: {nil, 2} has 2 at key 2).
pub fn list(vm: &mut Vm, items: &[Value]) -> Value {
    if let Some(records) = &mut vm.host.records { return records.push(items); }
    let t = vm.table_with(items.len(), 0);
    // SAFETY: `t` is the table made above, and nothing collects until it is returned.
    let table = unsafe { &mut *t.as_ptr::<Table>() };
    for (i, &v) in items.iter().enumerate() {
        table.set_int(&mut vm.heap, FIRST + i as i64, v);
    }
    t
}

/// A cell: a shared, assignable binding (captured and assigned).
pub fn cell(vm: &mut Vm, v: Value) -> Value {
    list(vm, &[v])
}

/// Raw `t[i]` of a cell or environment (a table of the array part, `i` from 1): the item in place
/// when the array part holds it, else the generic read.
#[inline(always)]
fn raw_item(vm: &mut Vm, t: Value, i: i64) -> Value {
    if let Some(id) = t.record_id() { return vm.record_get(id, Value::int(i)); }
    if t.is(TAG_TABLE) {
        // SAFETY: a table value references a live table.
        if let Some(&v) = unsafe { &*t.as_ptr::<Table>() }.arr().get((i as usize).wrapping_sub(1)) {
            return v;
        }
    }
    vm.get(t, Value::int(i))
}

#[inline(always)]
pub fn cell_get(vm: &mut Vm, c: Value) -> Value {
    raw_item(vm, c, FIRST)
}

/// Stores into a cell: a raw integer-key set on the table.
#[inline(always)]
pub fn cell_set(vm: &mut Vm, c: Value, v: Value) {
    if let Some(id) = c.record_id() {
        let _ = vm.record_put(id, Value::int(FIRST), v);
        return;
    }
    if c.is(TAG_TABLE) {
        // SAFETY: a table value references a live table.
        unsafe { &mut *c.as_ptr::<Table>() }.set_int(&mut vm.heap, FIRST, v);
        return;
    }
    let _ = vm.set(c, Value::int(FIRST), v);
}

/// Slot `slot` of a closure's environment.
#[inline(always)]
pub fn env(vm: &mut Vm, env: Value, slot: usize) -> Value {
    raw_item(vm, env, slot as i64)
}

/// A flat closure: function `id` with its captured cells and values, callable through `meta`.
pub fn closure(vm: &mut Vm, meta: Value, id: usize, caps: &[Value]) -> Value {
    let t = vm.table_with(caps.len() + 1, 0);
    let items = std::iter::once(Value::int(id as i64)).chain(caps.iter().copied());
    // SAFETY: `t` is the table made above, and nothing collects until it is returned.
    let table = unsafe { &mut *t.as_ptr::<Table>() };
    for (i, v) in items.enumerate() {
        table.set_int(&mut vm.heap, CLOSURE_ID + i as i64, v);
    }
    vm.set_metatable(t, meta);
    t
}

/// The function index of `f` when it is one of the program's closures (its metatable is `meta`).
#[inline(always)]
pub fn closure_id(vm: &mut Vm, meta: Value, f: Value) -> Option<usize> {
    (f.is(TAG_TABLE) && vm.get_metatable(f) == meta).then(|| raw_item(vm, f, CLOSURE_ID).as_int() as usize)
}

/// The metatable of a program's closures, pinned: `__call` is the program's dispatch native.
/// Made once per program, when it is installed.
pub fn closure_meta(vm: &mut Vm, call: NativeFn) -> R {
    let m = vm.table();
    vm.root_forever(m);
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

    /// Mutates the buffer. SAFETY: callers hold no other reference into it (each closure takes
    /// and drops its own, and no buffer reference outlives the call).
    fn with_buf<T>(&self, f: impl FnOnce(&mut Vec<Value>) -> T) -> T {
        // SAFETY: as documented; the program runs on one thread.
        f(unsafe { &mut *self.vals.get() })
    }

    /// The buffer's values. SAFETY: no mutable reference into the buffer is live (`with_buf`
    /// callers drop theirs before returning).
    fn values(&self) -> &[Value] {
        // SAFETY: as documented.
        unsafe { &*self.vals.get() }
    }

    /// All the values of the call that returned `first`.
    pub fn all(&self, first: Value) -> &[Value] {
        self.fill_with(&[], first)
    }

    /// Fills the buffer with `fixed` followed by the current values (`first` when single).
    fn fill_with(&self, fixed: &[Value], first: Value) -> &[Value] {
        let n = self.n.get();
        self.with_buf(|buf| {
            if n == ONE {
                buf.clear();
                buf.push(first);
            } else {
                buf.truncate(n);
            }
            buf.splice(0..0, fixed.iter().copied());
        });
        self.values()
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
#[inline]
pub fn set(r: &Results, vals: &[Value]) -> Value {
    r.with_buf(|buf| {
        buf.clear();
        buf.extend_from_slice(vals);
    });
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
    let out = r.fill_with(fixed, first).to_vec();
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
#[inline]
pub fn ret(vm: &mut Vm, a: Args, r: &Results, first: Value) -> usize {
    let n = r.n.replace(ONE);
    if n == ONE { vm.ret(a, &[first]) } else { vm.ret(a, &r.values()[..n]) }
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
