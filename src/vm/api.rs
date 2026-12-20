//! The API the front ends and the builtin libraries code against. Values Rust holds are not roots
//! by themselves: a collection runs only inside `call` (and the calls natives make), so a value held
//! across one must be in a root (`root_forever` or a scope), on the stack (a native's arguments) or reachable from a root.

use super::arith::{self, N, Order};
use super::{Args, Name, NativeFn, Vm};
use crate::heap::str::Str;
use crate::heap::table::{Grow, NotAKey, Table};
use crate::proto::Proto;
use crate::value::{TAG_FUNC, TAG_STR, TAG_TABLE, Value};

impl Vm {
    /// The main chunk of `proto`: a closure (any upvalues it declares start closed, nil).
    pub fn load(&mut self, proto: Box<Proto>) -> Value {
        let f = self.heap.load_fun(proto);
        // SAFETY: just loaded.
        let upvals = unsafe { &(*f).upvals };
        let n = upvals.len();
        let func = self.heap.func(f, None, n);
        for i in 0..n {
            let u = self.heap.upval_closed(Value::NIL);
            // SAFETY: just made; `func` has `n` upvalues.
            unsafe { (*func).set_upval(i, u) };
        }
        Value::ptr(TAG_FUNC, func)
    }

    /// Calls `f` with `args`: its results, or the error value.
    pub fn call(&mut self, f: Value, args: &[Value]) -> Result<Vec<Value>, Value> {
        self.call_with(f, args, <[Value]>::to_vec)
    }

    /// Calls `f` and hands its results, read in place on the stack, to `take`.
    pub fn call_with<T>(&mut self, f: Value, args: &[Value], take: impl FnOnce(&[Value]) -> T) -> Result<T, Value> {
        let func = self.scratch();
        // SAFETY: the free area is above every live frame; the write is checked against the end.
        unsafe {
            if func.add(args.len() + 1) >= self.stack_end {
                return Err(self.error_msg("stack overflow"));
            }
            *func = f;
            std::ptr::copy_nonoverlapping(args.as_ptr(), func.add(1), args.len());
            self.note_written(func.add(args.len() + 1));
            let n = self.call_at(self.index_of(func), args.len())?;
            let r = take(std::slice::from_raw_parts(func, n));
            // The slots are dead now: a frame laid here later must not keep their values alive
            // through registers it has not written yet.
            std::slice::from_raw_parts_mut(func, n.max(args.len() + 1)).fill(Value::NIL);
            Ok(r)
        }
    }

    /// Collects at the next safe point: the data of a finished phase (a load) is dead.
    pub fn collect_soon(&mut self) {
        self.heap.collect_soon();
    }
    #[inline]
    pub fn string(&mut self, s: &[u8]) -> Value {
        self.heap.str_value(s)
    }
    #[inline]
    pub fn table(&mut self) -> Value {
        self.heap.table_value(0, 0)
    }
    /// A table with room for `narr` array items and `nrec` other keys (`table.new`).
    pub fn table_with(&mut self, narr: usize, nrec: usize) -> Value {
        self.heap.table_value(narr, nrec)
    }
    /// The integer `i` (boxed when it does not fit unboxed).
    pub fn int(&mut self, i: i64) -> Value {
        self.heap.int(i)
    }
    /// The function value of native `f`: one per Rust function, so identity is preserved.
    pub fn native(&mut self, f: NativeFn) -> Value {
        let key = f as usize;
        if let Some(&v) = self.natives.get(&key) {
            return v;
        }
        let v = self.heap.func_value(std::ptr::null(), Some(f), 0);
        self.natives.insert(key, v);
        v
    }

    /// Raw `t[k] = v`; Err: a nil or NaN key, or `t` is not a table.
    #[inline]
    pub fn set(&mut self, t: Value, k: Value, v: Value) -> Result<(), Value> {
        if !t.is(TAG_TABLE) {
            return Err(self.error_msg("table expected"));
        }
        self.raw_set(t, k, v, Grow::Create).map_err(|()| self.err)
    }
    /// Raw `t[k]` (nil when `t` is not a table).
    pub fn get(&mut self, t: Value, k: Value) -> Value {
        if t.is(TAG_TABLE) { self.raw_get(t, k) } else { Value::NIL }
    }
    /// `t[k]` with `__index`.
    pub fn index_value(&mut self, t: Value, k: Value) -> Result<Value, Value> {
        self.index_typed(t, k).map_err(|()| self.err)
    }
    /// `t[k] = v` with `__newindex`.
    pub fn newindex_value(&mut self, t: Value, k: Value, v: Value) -> Result<(), Value> {
        self.newindex_typed(t, k, v, Grow::Follow).map_err(|()| self.err)
    }
    /// Allocates a new empty ephemeron table (`weak_keys = true`).
    pub fn weak_table(&mut self) -> Value {
        let t = self.table();
        // SAFETY: `self.table()` returns a newly allocated live table.
        unsafe { (*t.as_ptr::<Table>()).weak_keys = true };
        t
    }
    /// Raw `#v` of a table (its border) or a string (safe via branded `NoGc` token).
    pub fn raw_len(&self, v: Value) -> Option<usize> {
        let gc = self.no_gc();
        match v.typed(gc) {
            crate::heap::handle::TypedValue::Table(t) => Some(t.as_ref(gc).len()),
            crate::heap::handle::TypedValue::Str(s) => Some(s.bytes(gc).len()),
            _ => None,
        }
    }
    /// The entry after key `k` of table `t` (`next`); Err for a key not in the table.
    pub fn next(&mut self, t: Value, k: Value) -> Result<Option<(Value, Value)>, Value> {
        let k = self.norm_key(k).unwrap_or(Value::NIL);
        if let Some(id) = t.record_id() {
            return self.record_next(id, k).map_err(|NotAKey| self.error_at("invalid key to 'next'"));
        }
        if !t.is(TAG_TABLE) {
            return Err(self.error_at("table expected by 'next'"));
        }
        // SAFETY: the tag check above excludes Blocks and other non-table values.
        match unsafe { (*t.as_ptr::<Table>()).next(k) } {
            Ok(e) => Ok(e),
            Err(NotAKey) => Err(self.error_at("invalid key to 'next'")),
        }
    }
    pub fn get_metatable(&self, v: Value) -> Value {
        let m = self.metatable(v);
        if m.is_null() { Value::NIL } else { Value::ptr(TAG_TABLE, m) }
    }
    /// Sets table `t`'s metatable (`m` a table or nil).
    pub fn set_metatable(&mut self, t: Value, m: Value) {
        assert!(t.is(TAG_TABLE) && (m.is_nil() || m.is(TAG_TABLE)), "invalid metatable operands");
        // SAFETY: t is a table and m is a table or nil.
        unsafe { (*t.as_ptr::<Table>()).set_meta(&mut self.heap.shapes, if m.is_nil() { std::ptr::null_mut() } else { m.as_ptr() }) }
    }
    /// The metatable of every string (the string library sets it).
    pub fn set_string_metatable(&mut self, m: Value) {
        self.string_meta = if m.is_nil() { std::ptr::null_mut() } else { m.as_ptr() };
    }
    /// The metatable of every function (optional; used by JS for function properties).
    pub fn set_func_metatable(&mut self, m: Value) {
        self.func_meta = if m.is_nil() { std::ptr::null_mut() } else { m.as_ptr() };
    }
    /// The metatable of every number (optional; used by JS for Number.prototype methods).
    pub fn set_num_metatable(&mut self, m: Value) {
        self.num_meta = if m.is_nil() { std::ptr::null_mut() } else { m.as_ptr() };
    }
    /// Metafield `name` of `v`'s metatable (nil if none).
    #[inline]
    pub fn metafield(&mut self, v: Value, name: &str) -> Value {
        let m = self.metatable(v);
        if m.is_null() {
            return Value::NIL;
        }
        let k = self.heap.str(name.as_bytes());
        // SAFETY: a live metatable.
        unsafe { (*m).get_str(k) }
    }

    pub fn globals(&self) -> Value {
        Value::ptr(TAG_TABLE, self.globals)
    }
    pub fn set_global(&mut self, name: &str, v: Value) {
        let k = self.heap.str(name.as_bytes());
        // SAFETY: the globals table is live.
        unsafe { (*self.globals).set_str(&mut self.heap, k, v, Grow::Create) };
    }
    pub fn get_global(&mut self, name: &str) -> Value {
        let k = self.heap.str(name.as_bytes());
        // SAFETY: the globals table is live.
        unsafe { (*self.globals).get_str(k) }
    }
    pub fn register_native(&mut self, name: &str, f: NativeFn) {
        let v = self.native(f);
        self.set_global(name, v);
    }

    /// Argument `i` of a native call (nil past the end).
    #[inline]
    pub fn arg(&self, a: Args, i: usize) -> Value {
        // SAFETY: a native's arguments are on the stack.
        if i < a.n { unsafe { *self.stack.add(a.base + i) } } else { Value::NIL }
    }
    /// Writes a native call's results; returns their count. They may overwrite the arguments.
    #[inline]
    pub fn ret(&mut self, a: Args, vals: &[Value]) -> usize {
        let dst = self.slot(a.base - 1);
        // SAFETY: inside the reservation (checked).
        unsafe {
            assert!(dst.add(vals.len()) < self.stack_end, "stack overflow in native results");
            std::ptr::copy(vals.as_ptr(), dst, vals.len());
            self.note_written(dst.add(vals.len()));
        }
        vals.len()
    }
    /// A native's arguments in place. They stay put for the native's whole run: a call it makes
    /// lays its frames above them.
    #[inline]
    pub fn args(&self, a: Args) -> &[Value] {
        // SAFETY: `a` names live stack slots inside the reservation.
        unsafe { std::slice::from_raw_parts(self.slot(a.base), a.n) }
    }
    /// Returns the native's own arguments from the `from`-th (0-based) on, moved in place.
    pub fn ret_args(&mut self, a: Args, from: usize) -> usize {
        let n = a.n.saturating_sub(from);
        // SAFETY: the arguments are on the stack; the results go just below them.
        unsafe { std::ptr::copy(self.slot(a.base + from), self.slot(a.base - 1), n) };
        n
    }
    /// Returns `true` and the `n` results a `call_at` of the native's first argument left in place.
    pub fn ret_flagged(&mut self, a: Args, n: usize) -> usize {
        // SAFETY: the slot below the arguments is the native's own (where its results go).
        unsafe { *self.slot(a.base - 1) = Value::TRUE };
        n + 1
    }
    /// Calls the value at stack index `func` with the `nargs` values above it, in place: the result
    /// count (results from `func`) or the error. (`pcall` runs its function this way.) The callee
    /// reads as called from Rust (`enter_rust_frame`).
    pub fn call_at(&mut self, func: usize, nargs: usize) -> Result<usize, Value> {
        let caller = self.ci;
        self.enter_rust_frame();
        let n = self.call_slot(self.slot(func), nargs);
        self.ci = caller;
        n
    }
    /// The value at stack index `i` (results of `call_at`).
    pub fn stack_get(&self, i: usize) -> Value {
        // SAFETY: inside the reservation.
        unsafe { *self.slot(i) }
    }
    /// The bytes of a string value.
    #[inline]
    pub fn str_bytes(&self, v: Value) -> Option<&[u8]> {
        str_bytes_of(v)
    }

    /// The number of `v` (no string coercion).
    #[inline]
    pub fn number(v: Value) -> Option<N> {
        arith::number(v)
    }
    /// The number of `v`, numeric strings converted.
    pub fn to_number(v: Value) -> Option<N> {
        arith::to_number(v)
    }
    pub fn raw_equal(a: Value, b: Value) -> bool {
        arith::raw_eq(a, b)
    }
    pub fn arith_value(&mut self, op: arith::Arith, a: Value, b: Value) -> Result<Value, Value> {
        self.arith_typed(op, a, b).map_err(|()| self.err)
    }
    pub fn equal_value(&mut self, a: Value, b: Value) -> Result<bool, Value> {
        self.equal_typed(a, b).map_err(|()| self.err)
    }
    pub fn less_than(&mut self, a: Value, b: Value) -> Result<bool, Value> {
        self.order_typed(Order::Lt, a, b).map_err(|()| self.err)
    }
    pub fn less_equal(&mut self, a: Value, b: Value) -> Result<bool, Value> {
        self.order_typed(Order::Le, a, b).map_err(|()| self.err)
    }
    pub fn concat_values(&mut self, vs: &[Value]) -> Result<Value, Value> {
        self.concat(vs).map_err(|()| self.err)
    }

    /// The text `tostring` gives `v` without `__tostring`/`__name`.
    pub fn raw_tostring(&self, v: Value, out: &mut Vec<u8>) {
        if Self::append_text(v, out) {
            return;
        }
        let s = match v.tag() {
            TAG_TABLE => format!("table: {:#x}", v.payload()),
            TAG_FUNC => format!("function: {:#x}", v.payload()),
            _ if v.is_nil() => "nil".into(),
            _ if v == Value::TRUE => "true".into(),
            _ if v == Value::FALSE => "false".into(),
            _ => format!("userdata: {:#x}", v.payload()),
        };
        out.extend_from_slice(s.as_bytes());
    }
    /// `tostring(v)`, with `__tostring` and `__name`.
    pub fn tostring(&mut self, v: Value) -> Result<Value, Value> {
        let h = self.metamethod(v, Name::ToString);
        if !h.is_nil() {
            let r = self.call_mm(h, &[v]).map_err(|()| self.err)?;
            return if r.is(TAG_STR) { Ok(r) } else { Err(self.error_at("'__tostring' must return a string")) };
        }
        if v.is(TAG_STR) {
            return Ok(v);
        }
        let mut out = Vec::new();
        let name = self.metamethod(v, Name::TypeName);
        match self.str_bytes(name) {
            Some(n) if v.is(TAG_TABLE) => out.extend_from_slice(format!("{}: {:#x}", String::from_utf8_lossy(n), v.payload()).as_bytes()),
            _ => self.raw_tostring(v, &mut out),
        }
        Ok(self.heap.str_value(&out))
    }
    /// `tostring(v)` as bytes (an error of `__tostring` gives its message).
    pub fn print_value(&mut self, v: Value) -> Vec<u8> {
        match self.tostring(v) {
            // SAFETY: `tostring` returns a live string value.
            Ok(s) => unsafe { Str::bytes(s.as_ptr()) }.to_vec(),
            Err(e) => {
                let mut out = Vec::new();
                self.raw_tostring(e, &mut out);
                out
            }
        }
    }
    /// Appends bytes to standard output (buffered; flushed by `flush` and when the VM drops).
    pub fn write(&mut self, b: &[u8]) {
        self.write_out(b);
    }
    /// Whether the running native was called from Rust (under a Rust frame) rather than by Lua.
    pub(crate) fn native_from_rust(&self) -> bool {
        // SAFETY: the running frame is live.
        unsafe { (*self.ci).pc.is_null() }
    }
    /// For a running native, the position prefix ("name:line: ") of the Lua function `level`
    /// levels up (`luaL_where`): level 1 is the native's caller. Natives push no frame, so that is
    /// the running frame (a Rust frame, without position, when Rust called it). Level 0 (the
    /// native itself) has no position.
    pub fn where_at(&self, level: usize) -> String {
        match level.checked_sub(1) {
            Some(l) => self.position(l),
            None => String::new(),
        }
    }
}

/// The bytes of `v` when it is a string: `Vm::str_bytes` without the VM, so a store the VM lends
/// out can be read alongside it.
#[inline]
pub fn str_bytes_of<'a>(v: Value) -> Option<&'a [u8]> {
    // SAFETY: a string value references a live string.
    v.is(TAG_STR).then(|| unsafe { Str::bytes(v.as_ptr()) })
}
