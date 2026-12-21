//! The API the front ends and the builtin libraries code against. Values Rust holds are not roots
//! by themselves: a collection runs only inside `call` (and the calls natives make), so a value held
//! across one must be in a root (`root_forever` or a scope), on the stack (a native's arguments) or reachable from a root.

use super::arith::{self, N, Order};
use super::{Args, Name, NativeFn, Vm};
use crate::heap::str::Str;
use crate::heap::table::{Grow, NotAKey, Table};
use crate::proto::Proto;
use crate::value::{TAG_FUNC, TAG_STR, TAG_TABLE, Value};

// Public raw-Value entry points are unsafe. The safe methods with their short names are only
// visible inside this crate, where callers are responsible for keeping Values VM-local and live.
macro_rules! trusted_mut {
    ($name:ident => $unchecked:ident ($($arg:ident: $ty:ty),*) -> $ret:ty) => {
        pub(crate) fn $name(&mut self, $($arg: $ty),*) -> $ret {
            // SAFETY: in-crate runtime paths pass Values owned by this VM and obey rooting rules.
            unsafe { self.$unchecked($($arg),*) }
        }
    };
}
macro_rules! trusted_ref {
    ($name:ident => $unchecked:ident ($($arg:ident: $ty:ty),*) -> $ret:ty) => {
        pub(crate) fn $name(&self, $($arg: $ty),*) -> $ret {
            // SAFETY: in-crate runtime paths pass Values owned by this VM and obey rooting rules.
            unsafe { self.$unchecked($($arg),*) }
        }
    };
}

/// A snapshot of the VM's retained memory, for diagnostics (`qx test262 --stats`).
#[derive(Clone, Copy, Debug, Default)]
pub struct HeapStats {
    pub arena_bytes: usize,
    pub threshold: usize,
    pub allocs: u64,
    pub tables: usize,
    pub funcs: usize,
    pub upvals: usize,
    pub bigints: usize,
    pub funs: usize,
    pub strs: usize,
    pub shapes: usize,
    pub pinned: usize,
    pub block_nodes: u32,
    pub block_syms: usize,
    pub block_strs: usize,
    pub mark_gray_cap: usize,
    pub mark_funs_cap: usize,
    pub mark_weak_cap: usize,
}

impl Vm {
    /// Counts and sizes of the objects this VM retains, without collecting.
    pub fn heap_stats(&self) -> HeapStats {
        HeapStats {
            arena_bytes: self.heap.arena.bytes,
            threshold: self.heap.threshold,
            allocs: self.heap.allocs,
            tables: self.heap.tables.iter().count(),
            funcs: self.heap.funcs.iter().count(),
            upvals: self.heap.upvals.iter().count(),
            bigints: self.heap.bigints.len(),
            funs: self.heap.funs.len(),
            strs: self.heap.strs.len(),
            shapes: self.heap.shapes.len(),
            pinned: self.pinned.len(),
            block_nodes: self.blocks.nodes(),
            block_syms: self.blocks.syms.len(),
            block_strs: self.block_strs.len(),
            mark_gray_cap: self.heap.mark_gray.capacity(),
            mark_funs_cap: self.heap.mark_funs.capacity(),
            mark_weak_cap: self.heap.mark_weak.capacity(),
        }
    }

    /// Re-seats empty hash-table sentinels copied from the build process into an image.
    pub(crate) fn after_image_adopt(&mut self) {
        if self.natives.is_empty() { self.natives = crate::hash::FastMap::default(); }
        if self.heap.bigints.is_empty() { self.heap.bigints = crate::hash::FastMap::default(); }
        if self.heap.finalizers.is_empty() { self.heap.finalizers = crate::hash::FastMap::default(); }
        self.host.prim_builders.after_image_adopt();
        self.str_cache = [(0, 0, 0); 512];
    }

    /// Attaches host-owned data to a live table; it is dropped when the table is swept.
    pub(crate) fn set_finalizer<T: std::any::Any + Send + Sync + 'static>(&mut self, obj: Value, data: T) {
        if obj.is(TAG_TABLE) {
            self.heap.finalizers.insert(obj.as_ptr::<Table>() as usize, std::sync::Arc::new(data));
        }
    }

    /// The main chunk of `proto`: a closure (any upvalues it declares start closed, nil).
    pub(crate) fn load(&mut self, proto: Box<Proto>) -> Value {
        // SAFETY: in-crate loaders build prototypes from this VM's own Values.
        unsafe { self.load_unchecked(proto) }
    }
    /// Loads a prototype containing raw Values into this VM.
    ///
    /// # Safety
    /// Every heap value in `proto` and its nested prototypes must be live and owned by this VM.
    pub unsafe fn load_unchecked(&mut self, proto: Box<Proto>) -> Value {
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
    ///
    /// # Safety
    /// Every heap value in `f` and `args` must be live and owned by this VM. A value that must
    /// survive a collection during the call must also be reachable from a root.
    pub(crate) fn call(&mut self, f: Value, args: &[Value]) -> Result<Vec<Value>, Value> {
        // SAFETY: in-crate callers pass live values owned by this VM.
        unsafe { self.call_unchecked(f, args) }
    }
    pub unsafe fn call_unchecked(&mut self, f: Value, args: &[Value]) -> Result<Vec<Value>, Value> {
        // SAFETY: forwarded from this function's caller.
        unsafe { self.call_with_unchecked(f, args, <[Value]>::to_vec) }
    }

    /// Calls `f` and hands its results, read in place on the stack, to `take`.
    ///
    /// # Safety
    /// Every heap value in `f` and `args` must be live and owned by this VM. A value that must
    /// survive a collection during the call must also be reachable from a root.
    pub(crate) fn call_with<T>(&mut self, f: Value, args: &[Value], take: impl FnOnce(&[Value]) -> T) -> Result<T, Value> {
        // SAFETY: in-crate callers pass live values owned by this VM.
        unsafe { self.call_with_unchecked(f, args, take) }
    }
    pub unsafe fn call_with_unchecked<T>(&mut self, f: Value, args: &[Value], take: impl FnOnce(&[Value]) -> T) -> Result<T, Value> {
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
    /// Collects immediately. Only at a safe point (a native call or dispatch loop),
    /// where every live value is rooted on the stack or in a root scope.
    pub fn collect_now(&mut self) {
        self.collect();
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
    ///
    /// # Safety
    /// The native must only return heap values owned by the VM passed to it, and must follow the
    /// same rooting rules as other raw `Value` APIs.
    pub(crate) fn native(&mut self, f: NativeFn) -> Value {
        // SAFETY: in-crate native functions obey this VM's raw Value contract.
        unsafe { self.native_unchecked(f) }
    }
    pub unsafe fn native_unchecked(&mut self, f: NativeFn) -> Value {
        let key = f as usize;
        if let Some(&v) = self.natives.get(&key) {
            return v;
        }
        let v = self.heap.func_value(std::ptr::null(), Some(f), 0);
        self.natives.insert(key, v);
        v
    }

    /// Raw `t[k] = v`; Err: a nil or NaN key, or `t` is not a table.
    ///
    /// # Safety
    /// Every heap value in `t`, `k`, and `v` must be live and owned by this VM.
    #[inline]
    pub(crate) fn set(&mut self, t: Value, k: Value, v: Value) -> Result<(), Value> {
        // SAFETY: in-crate callers pass live values owned by this VM.
        unsafe { self.set_unchecked(t, k, v) }
    }
    pub unsafe fn set_unchecked(&mut self, t: Value, k: Value, v: Value) -> Result<(), Value> {
        if !t.is(TAG_TABLE) {
            return Err(self.error_msg("table expected"));
        }
        self.raw_set(t, k, v, Grow::Create).map_err(|()| self.err)
    }
    /// Raw `t[k]` (nil when `t` is not a table).
    ///
    /// # Safety
    /// Every heap value in `t` and `k` must be live and owned by this VM.
    pub(crate) fn get(&mut self, t: Value, k: Value) -> Value {
        // SAFETY: in-crate callers pass live values owned by this VM.
        unsafe { self.get_unchecked(t, k) }
    }
    pub unsafe fn get_unchecked(&mut self, t: Value, k: Value) -> Value {
        if t.is(TAG_TABLE) { self.raw_get(t, k) } else { Value::NIL }
    }
    /// `t[k]` with `__index`.
    ///
    /// # Safety
    /// Every heap value in `t` and `k` must be live and owned by this VM.
    pub(crate) fn index_value(&mut self, t: Value, k: Value) -> Result<Value, Value> {
        // SAFETY: in-crate callers pass live values owned by this VM.
        unsafe { self.index_value_unchecked(t, k) }
    }
    pub unsafe fn index_value_unchecked(&mut self, t: Value, k: Value) -> Result<Value, Value> {
        self.index_typed(t, k).map_err(|()| self.err)
    }
    /// `t[k] = v` with `__newindex`.
    ///
    /// # Safety
    /// Every heap value in `t`, `k`, and `v` must be live and owned by this VM.
    pub(crate) fn newindex_value(&mut self, t: Value, k: Value, v: Value) -> Result<(), Value> {
        // SAFETY: in-crate callers pass live values owned by this VM.
        unsafe { self.newindex_value_unchecked(t, k, v) }
    }
    pub unsafe fn newindex_value_unchecked(&mut self, t: Value, k: Value, v: Value) -> Result<(), Value> {
        self.newindex_typed(t, k, v, Grow::Follow).map_err(|()| self.err)
    }
    /// Allocates a new empty ephemeron table (`weak_keys = true`).
    pub fn weak_table(&mut self) -> Value {
        let t = self.table();
        // SAFETY: `self.table()` returns a newly allocated live table.
        unsafe { (*t.as_ptr::<Table>()).weak_keys = true };
        t
    }
    trusted_ref!(raw_len => raw_len_unchecked (v: Value) -> Option<usize>);
    /// Raw `#v` of a table or string, accepting an unchecked Value from Rust.
    ///
    /// # Safety
    /// If `v` is a heap value, it must be live and owned by this VM.
    ///
    /// ```compile_fail
    /// use ql::Vm;
    /// let mut owner = Vm::new();
    /// let receiver = Vm::new();
    /// let value = owner.table();
    /// let _ = receiver.raw_len_unchecked(value);
    /// ```
    pub unsafe fn raw_len_unchecked(&self, v: Value) -> Option<usize> {
        let gc = self.no_gc();
        // SAFETY: forwarded from this function's caller.
        match unsafe { v.typed(gc) } {
            crate::heap::handle::TypedValue::Table(t) => {
                // SAFETY: forwarded from this function's caller.
                Some(unsafe { t.as_ref(gc) }.len())
            }
            crate::heap::handle::TypedValue::Str(s) => {
                // SAFETY: forwarded from this function's caller.
                Some(unsafe { s.bytes(gc) }.len())
            }
            _ => None,
        }
    }
    trusted_mut!(next => next_unchecked (t: Value, k: Value) -> Result<Option<(Value, Value)>, Value>);
    /// The entry after key `k` of table `t` (`next`); Err for a key not in the table.
    ///
    /// # Safety
    /// `t` must be a live table owned by this VM, and `k` must be an immediate or a live value
    /// owned by this VM.
    pub unsafe fn next_unchecked(&mut self, t: Value, k: Value) -> Result<Option<(Value, Value)>, Value> {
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
    trusted_ref!(get_metatable => get_metatable_unchecked (v: Value) -> Value);
    /// Returns the metatable of a raw Value.
    ///
    /// # Safety
    /// If `v` is a heap value, it must be live and owned by this VM.
    pub unsafe fn get_metatable_unchecked(&self, v: Value) -> Value {
        let m = self.metatable(v);
        if m.is_null() { Value::NIL } else { Value::ptr(TAG_TABLE, m) }
    }
    trusted_mut!(set_metatable => set_metatable_unchecked (t: Value, m: Value) -> ());
    /// Sets table `t`'s metatable (`m` a table or nil).
    ///
    /// # Safety
    /// `t` and non-nil `m` must be live tables owned by this VM.
    pub unsafe fn set_metatable_unchecked(&mut self, t: Value, m: Value) {
        assert!(t.is(TAG_TABLE) && (m.is_nil() || m.is(TAG_TABLE)), "invalid metatable operands");
        // SAFETY: t is a table and m is a table or nil.
        unsafe { (*t.as_ptr::<Table>()).set_meta(&mut self.heap.shapes, if m.is_nil() { std::ptr::null_mut() } else { m.as_ptr() }) }
    }
    trusted_mut!(set_string_metatable => set_string_metatable_unchecked (m: Value) -> ());
    /// Sets the metatable of every string in this VM.
    ///
    /// # Safety
    /// A non-nil `m` must be a live table owned by this VM.
    pub unsafe fn set_string_metatable_unchecked(&mut self, m: Value) {
        self.string_meta = if m.is_nil() { std::ptr::null_mut() } else { m.as_ptr() };
    }
    trusted_mut!(metafield => metafield_unchecked (v: Value, name: &str) -> Value);
    /// Metafield `name` of `v`'s metatable (nil if none).
    ///
    /// # Safety
    /// If `v` is a heap value, it must be live and owned by this VM.
    pub unsafe fn metafield_unchecked(&mut self, v: Value, name: &str) -> Value {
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
    trusted_mut!(set_global => set_global_unchecked (name: &str, v: Value) -> ());
    /// Sets a global to a raw Value.
    ///
    /// # Safety
    /// If `v` is a heap value, it must be live and owned by this VM.
    pub unsafe fn set_global_unchecked(&mut self, name: &str, v: Value) {
        let k = self.heap.str(name.as_bytes());
        // SAFETY: the globals table is live.
        unsafe { (*self.globals).set_str(&mut self.heap, k, v, Grow::Create) };
    }
    pub fn get_global(&mut self, name: &str) -> Value {
        let k = self.heap.str(name.as_bytes());
        // SAFETY: the globals table is live.
        unsafe { (*self.globals).get_str(k) }
    }
    trusted_mut!(register_native => register_native_unchecked (name: &str, f: NativeFn) -> ());
    /// Registers a native function as a global.
    ///
    /// # Safety
    /// `f` must only return heap values owned by this VM and must follow the rooting rules for raw
    /// values.
    pub unsafe fn register_native_unchecked(&mut self, name: &str, f: NativeFn) {
        // SAFETY: forwarded from this function's caller.
        let v = self.native(f);
        // SAFETY: `v` was just created by this VM.
        self.set_global(name, v);
    }

    trusted_ref!(arg => arg_unchecked (a: Args, i: usize) -> Value);
    /// Argument `i` of a native call (nil past the end).
    ///
    /// # Safety
    /// `a` must describe a live native argument area of this VM.
    pub unsafe fn arg_unchecked(&self, a: Args, i: usize) -> Value {
        // SAFETY: a native's arguments are on the stack.
        if i < a.n { unsafe { *self.stack.add(a.base + i) } } else { Value::NIL }
    }
    trusted_mut!(ret => ret_unchecked (a: Args, vals: &[Value]) -> usize);
    /// Writes a native call's results; returns their count. They may overwrite the arguments.
    ///
    /// # Safety
    /// `a` must describe a live native call and every heap value in `vals` must be live and owned
    /// by this VM.
    pub unsafe fn ret_unchecked(&mut self, a: Args, vals: &[Value]) -> usize {
        let dst = self.slot(a.base - 1);
        // SAFETY: inside the reservation (checked).
        unsafe {
            assert!(dst.add(vals.len()) < self.stack_end, "stack overflow in native results");
            std::ptr::copy(vals.as_ptr(), dst, vals.len());
            self.note_written(dst.add(vals.len()));
        }
        vals.len()
    }
    trusted_ref!(args => args_unchecked (a: Args) -> &[Value]);
    /// A native's arguments in place. They stay put for the native's whole run: a call it makes
    /// lays its frames above them.
    ///
    /// # Safety
    /// `a` must describe a live native argument area of this VM.
    pub unsafe fn args_unchecked(&self, a: Args) -> &[Value] {
        // SAFETY: `a` names live stack slots inside the reservation.
        unsafe { std::slice::from_raw_parts(self.slot(a.base), a.n) }
    }
    trusted_mut!(ret_args => ret_args_unchecked (a: Args, from: usize) -> usize);
    /// Returns the native's own arguments from the `from`-th (0-based) on, moved in place.
    ///
    /// # Safety
    /// `a` must describe a live native argument area of this VM.
    pub unsafe fn ret_args_unchecked(&mut self, a: Args, from: usize) -> usize {
        let n = a.n.saturating_sub(from);
        // SAFETY: the arguments are on the stack; the results go just below them.
        unsafe { std::ptr::copy(self.slot(a.base + from), self.slot(a.base - 1), n) };
        n
    }
    trusted_mut!(ret_flagged => ret_flagged_unchecked (a: Args, n: usize) -> usize);
    /// Returns `true` and the `n` results a `call_at` of the native's first argument left in place.
    ///
    /// # Safety
    /// `a` must describe a live native argument area of this VM.
    pub unsafe fn ret_flagged_unchecked(&mut self, a: Args, n: usize) -> usize {
        // SAFETY: the slot below the arguments is the native's own (where its results go).
        unsafe { *self.slot(a.base - 1) = Value::TRUE };
        n + 1
    }
    trusted_mut!(call_at => call_at_unchecked (func: usize, nargs: usize) -> Result<usize, Value>);
    /// Calls the value at stack index `func` with the `nargs` values above it, in place: the result
    /// count (results from `func`) or the error. (`pcall` runs its function this way.) The callee
    /// reads as called from Rust (`enter_rust_frame`).
    ///
    /// # Safety
    /// `func` and the following `nargs` stack slots must be initialized values owned by this VM.
    pub unsafe fn call_at_unchecked(&mut self, func: usize, nargs: usize) -> Result<usize, Value> {
        let caller = self.ci;
        self.enter_rust_frame();
        let n = self.call_slot(self.slot(func), nargs);
        self.ci = caller;
        n
    }
    /// The value at stack index `i` (results of `call_at`).
    ///
    /// # Safety
    /// `i` must name an initialized stack slot of this VM.
    pub unsafe fn stack_get_unchecked(&self, i: usize) -> Value {
        // SAFETY: inside the reservation.
        unsafe { *self.slot(i) }
    }
    trusted_ref!(str_bytes => str_bytes_unchecked (v: Value) -> Option<&[u8]>);
    /// The bytes of a string value.
    ///
    /// # Safety
    /// If `v` is a string, it must be live and owned by this VM.
    pub unsafe fn str_bytes_unchecked(&self, v: Value) -> Option<&[u8]> {
        // SAFETY: forwarded from this function's caller.
        str_bytes_of(v)
    }

    /// The number of `v` (no string coercion).
    #[inline]
    pub(crate) fn number(v: Value) -> Option<N> {
        arith::number(v)
    }
    /// Reads an immediate or a raw big-integer Value as a number.
    ///
    /// # Safety
    /// If `v` has the big-integer tag, it must be a live big integer.
    pub unsafe fn number_unchecked(v: Value) -> Option<N> {
        arith::number(v)
    }
    /// The number of `v`, converting numeric strings as arithmetic does.
    pub(crate) fn to_number(v: Value) -> Option<N> {
        arith::to_number(v)
    }
    /// Reads an immediate or raw heap Value as a number, converting numeric strings.
    ///
    /// # Safety
    /// If `v` has a big-integer or string tag, it must be a live object.
    pub unsafe fn to_number_unchecked(v: Value) -> Option<N> {
        arith::to_number(v)
    }
    pub(crate) fn raw_equal(a: Value, b: Value) -> bool {
        // SAFETY: internal callers pass live Values owned by the VM that produced them.
        unsafe { Self::raw_equal_unchecked(a, b) }
    }
    /// Compares raw Values for primitive equality (`rawequal`).
    ///
    /// # Safety
    /// Any big-integer Value must be live. Raw pointer identity comparisons are otherwise
    /// independent of a VM.
    pub unsafe fn raw_equal_unchecked(a: Value, b: Value) -> bool {
        super::prim::raw_eq(a, b)
    }
    /// Applies an arithmetic operation to raw Values.
    ///
    /// # Safety
    /// Every heap value in `a` and `b` must be live and owned by this VM.
    pub unsafe fn arith_value_unchecked(&mut self, op: arith::Arith, a: Value, b: Value) -> Result<Value, Value> {
        self.arith_typed(op, a, b).map_err(|()| self.err)
    }
    /// Compares raw Values using their equality metamethod.
    ///
    /// # Safety
    /// Every heap value in `a` and `b` must be live and owned by this VM.
    pub unsafe fn equal_value_unchecked(&mut self, a: Value, b: Value) -> Result<bool, Value> {
        self.equal_typed(a, b).map_err(|()| self.err)
    }
    /// Compares raw Values using their less-than metamethod.
    ///
    /// # Safety
    /// Every heap value in `a` and `b` must be live and owned by this VM.
    pub unsafe fn less_than_unchecked(&mut self, a: Value, b: Value) -> Result<bool, Value> {
        self.order_typed(Order::Lt, a, b).map_err(|()| self.err)
    }
    /// Compares raw Values using their less-than-or-equal metamethod.
    ///
    /// # Safety
    /// Every heap value in `a` and `b` must be live and owned by this VM.
    pub unsafe fn less_equal_unchecked(&mut self, a: Value, b: Value) -> Result<bool, Value> {
        self.order_typed(Order::Le, a, b).map_err(|()| self.err)
    }
    pub(crate) fn concat_values(&mut self, vs: &[Value]) -> Result<Value, Value> {
        // SAFETY: in-crate callers pass live values owned by this VM.
        unsafe { self.concat_values_unchecked(vs) }
    }
    /// Concatenates raw Values.
    ///
    /// # Safety
    /// Every heap value in `vs` must be live and owned by this VM.
    pub unsafe fn concat_values_unchecked(&mut self, vs: &[Value]) -> Result<Value, Value> {
        self.concat(vs).map_err(|()| self.err)
    }

    trusted_ref!(raw_tostring => raw_tostring_unchecked (v: Value, out: &mut Vec<u8>) -> ());
    /// The text `tostring` gives `v` without `__tostring`/`__name`.
    ///
    /// # Safety
    /// If `v` is a heap value, it must be live and owned by this VM.
    pub unsafe fn raw_tostring_unchecked(&self, v: Value, out: &mut Vec<u8>) {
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
    trusted_mut!(tostring => tostring_unchecked (v: Value) -> Result<Value, Value>);
    /// `tostring(v)`, with `__tostring` and `__name`.
    ///
    /// # Safety
    /// If `v` is a heap value, it must be live and owned by this VM.
    pub unsafe fn tostring_unchecked(&mut self, v: Value) -> Result<Value, Value> {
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
    trusted_mut!(print_value => print_value_unchecked (v: Value) -> Vec<u8>);
    /// `tostring(v)` as bytes (an error of `__tostring` gives its message).
    ///
    /// # Safety
    /// If `v` is a heap value, it must be live and owned by this VM.
    pub unsafe fn print_value_unchecked(&mut self, v: Value) -> Vec<u8> {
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

/// The bytes of `v` when it is a string for trusted in-crate callers.
#[inline]
pub(crate) fn str_bytes_of<'a>(v: Value) -> Option<&'a [u8]> {
    // SAFETY: in-crate callers pass live strings owned by their VM.
    unsafe { str_bytes_of_unchecked(v) }
}

/// The bytes of a raw string Value, without requiring a VM handle.
///
/// # Safety
/// If `v` is a string, it must be live until the returned slice is no longer used.
pub unsafe fn str_bytes_of_unchecked<'a>(v: Value) -> Option<&'a [u8]> {
    // SAFETY: a string value references a live string.
    v.is(TAG_STR).then(|| unsafe { Str::bytes(v.as_ptr()) })
}
