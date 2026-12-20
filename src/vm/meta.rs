//! Metatables and indexing: raw access with key normalization, `__index`/`__newindex` chains,
//! metamethod calls, and the inline-cache fills of the cached ops (`site.rs`).

use crate::vm::abi::coded_prim;
use crate::proto::slot;
use super::depend::Dep;
use super::code::{generic, specialize};
use super::site::{DICT_ENTRY, Fact, Site, Way};
use super::{Name, Vm};
use crate::heap::shape::{NO_SLOT, Shape};
use crate::heap::str::Str;
use crate::heap::table::{Grow, Table};
use crate::value::{TAG_BLOCK, TAG_FUNC, TAG_STR, TAG_TABLE, Value};

/// `__index`/`__newindex` steps followed before giving up (Lua's MAXTAGLOOP).
const MAX_CHAIN: usize = 2000;

#[inline(always)]
fn tab<'a>(t: Value) -> &'a mut Table {
    // SAFETY: callers pass table values, which reference live tables.
    unsafe { &mut *t.as_ptr::<Table>() }
}

impl Vm {
    pub(crate) fn metatable(&self, v: Value) -> *mut Table {
        match v.tag() {
            TAG_TABLE => tab(v).meta(),
            TAG_STR => self.string_meta,
            TAG_FUNC => self.func_meta,
            _ if v.is_int() || v.is_float() => self.num_meta,
            _ => std::ptr::null_mut(),
        }
    }
    pub(crate) fn metamethod(&self, v: Value, n: Name) -> Value {
        let m = self.metatable(v);
        // SAFETY: a metatable is live.
        if m.is_null() { Value::NIL } else { unsafe { (*m).get_str(self.name(n)) } }
    }

    /// A key as tables store it: floats with an integer value become integers. Err: nil or NaN.
    pub(crate) fn norm_key(&mut self, k: Value) -> Result<Value, &'static str> {
        if k.is_float() {
            let f = k.as_float();
            if f.is_nan() {
                return Err("table index is NaN");
            }
            if let Some(i) = super::arith::float_to_int(f) {
                return Ok(self.heap.int(i));
            }
        }
        if k.is_nil() { Err("table index is nil") } else { Ok(k) }
    }
    pub(crate) fn raw_get(&mut self, t: Value, k: Value) -> Value {
        match self.norm_key(k) {
            Ok(k) => tab(t).get(k),
            Err(_) => Value::NIL,
        }
    }
    pub(crate) fn raw_set(&mut self, t: Value, k: Value, v: Value, grow: Grow) -> Result<(), ()> {
        match self.norm_key(k) {
            Ok(k) => {
                tab(t).set(&mut self.heap, k, v, grow);
                Ok(())
            }
            Err(m) => {
                self.err = self.error_at(m);
                Err(())
            }
        }
    }

    /// Calls metamethod `h` with `args` from Rust; its first result.
    pub(crate) fn call_mm(&mut self, h: Value, args: &[Value]) -> Result<Value, ()> {
        let f = self.scratch();
        // SAFETY: the free area has room for a callee and its arguments (checked by the call).
        unsafe {
            *f = h;
            std::ptr::copy_nonoverlapping(args.as_ptr(), f.add(1), args.len());
            self.note_written(f.add(args.len() + 1));
            match self.call_slot(f, args.len()) {
                Ok(n) => Ok(if n > 0 { *f } else { Value::NIL }),
                Err(e) => {
                    self.err = e;
                    Err(())
                }
            }
        }
    }

    coded_prim! {
        /// A metamethod `h(a, b)`, its first result: the one funnel for the calls a primitive body
        /// makes back into the interpreter (`call_mm`).
        fn call_mm2 => call_mm2_typed(&mut self, h: Value, a: Value, b: Value) -> Result<Value, ()> {
            self.call_mm(h, &[a, b])
        }
    }

    coded_prim! {
        /// `t[k]` with `__index`.
        fn index => index_typed(&mut self, t: Value, k: Value) -> Result<Value, ()> {
            let mut t = t;
            for _ in 0..MAX_CHAIN {
                let h = if t.is(TAG_TABLE) {
                    let v = self.raw_get(t, k);
                    if !v.is_nil() {
                        return Ok(v);
                    }
                    let h = self.metamethod(t, Name::Index);
                    if h.is_nil() {
                        return Ok(Value::NIL);
                    }
                    h
                } else if t.is(TAG_BLOCK) {
                    return Ok(self.block_get(t, k));
                } else {
                    let h = self.metamethod(t, Name::Index);
                    if h.is_nil() {
                        self.index_error(t);
                        return Err(());
                    }
                    h
                };
                if h.is(TAG_FUNC) {
                    return self.call_mm(h, &[t, k]);
                }
                t = h;
            }
            self.err = self.error_at("'__index' chain too long; possible loop");
            Err(())
        }
    }

    #[cold]
    fn index_error(&mut self, t: Value) {
        self.err = self.error_at(&format!("attempt to index a {} value{}", self.type_of(t), self.varinfo(slot::OBJECT)));
    }

    coded_prim! {
        /// `t[k] = v` with `__newindex`; a new string key grows shapes as `grow` says.
        fn newindex => newindex_typed(&mut self, t: Value, k: Value, v: Value, grow: Grow) -> Result<(), ()> {
            let mut t = t;
            for _ in 0..MAX_CHAIN {
                let h = if t.is(TAG_TABLE) {
                    let h = self.metamethod(t, Name::NewIndex);
                    if h.is_nil() || !self.raw_get(t, k).is_nil() {
                        return self.raw_set(t, k, v, grow);
                    }
                    h
                } else if t.is(TAG_BLOCK) {
                    return self.block_put(t, k, v).map_err(|e| self.err = e);
                } else {
                    let h = self.metamethod(t, Name::NewIndex);
                    if h.is_nil() {
                        self.index_error(t);
                        return Err(());
                    }
                    h
                };
                if h.is(TAG_FUNC) {
                    return self.call_mm(h, &[t, k, v]).map(drop);
                }
                t = h;
            }
            self.err = self.error_at("'__newindex' chain too long; possible loop");
            Err(())
        }
    }
}

/// Inline-cache fills.
impl Vm {
    coded_prim! {
        /// `t.key` for a cached op whose fast path missed; fills site `s`. A cell's site (`cell` not
        /// null) runs the cell's generic handler until the fill proves an inherited answer for a table
        /// receiver, which specializes the cell (`Fact::Proto`).
        #[cold]
        fn index_str => index_str_typed(&mut self, t: Value, key: *mut Str, s: *mut Site, cell: *mut u64) -> Result<Value, ()> {
            if !cell.is_null() {
                // SAFETY: a non-null cell is a live translated cell.
                unsafe { generic(cell) };
            }
            let kv = Value::ptr(TAG_STR, key);
            let (shape, slot, meta) = match t.tag() {
                TAG_TABLE => {
                    let tp = tab(t);
                    // SAFETY: shapes are permanent.
                    if unsafe { (*tp.shape()).dict } {
                        Self::fill_dict(tp, kv, s);
                        return self.index_typed(t, kv);
                    }
                    // SAFETY: a table's shape is permanent and live.
                    let slot = unsafe { Shape::find(tp.shape(), key) };
                    if slot != NO_SLOT && !tp.slots()[slot as usize].is_nil() {
                        // SAFETY: `s` is a site of the running function.
                        unsafe { (*s).fill(Way { shape: tp.shape(), slot, ..Way::EMPTY }) };
                        return Ok(tp.slots()[slot as usize]);
                    }
                    (tp.shape(), slot, tp.meta())
                }
                TAG_STR => (self.heap.shapes.string, NO_SLOT, self.string_meta),
                _ => return self.index_typed(t, kv),
            };
            if meta.is_null() {
                // SAFETY: as above.
                unsafe { (*s).fill(Way { shape, slot, ..Way::EMPTY }) };
                return Ok(Value::NIL);
            }
            if let Some(v) = Self::string_hit(t, meta, self.heap.shapes.string, s) {
                return Ok(v);
            }
            let Some(v) = self.fill_inherited(shape, slot, meta, key, s, cell) else { return self.index_typed(t, kv) };
            if !cell.is_null() && t.is(TAG_TABLE) {
                let fact = if slot == NO_SLOT { Fact::Proto } else { Fact::ProtoUnset };
                // SAFETY: a non-null cell is a live translated cell; `s` is its site.
                unsafe {
                    (*s).keep(fact);
                    specialize(cell, fact);
                }
            }
            Ok(v)
        }
    }

    /// Caches dictionary table `t`'s entry of `key` at site `s` (way 0), when it holds a non-nil value.
    fn fill_dict(t: &Table, key: Value, s: *mut Site) {
        if let Some(e) = t.hash().find(key).filter(|&e| !t.hash().ents()[e].1.is_nil()) {
            // SAFETY: `s` is a site of the running function.
            unsafe { (*s).ways[0] = Way { shape: DICT_ENTRY, slot: e as u32, holder: key, ..Way::EMPTY } };
        }
    }

    /// A string receiver's cached method (strings never reach the tables' fast path): a way of
    /// the string shape whose metatable still has its `__index`.
    #[inline]
    fn string_hit(t: Value, m: *mut Table, str_shape: *const Shape, s: *const Site) -> Option<Value> {
        if !t.is(TAG_STR) {
            return None;
        }
        // SAFETY: `m` is a live metatable, `s` a site; `mslot` is a slot of `mshape`.
        unsafe {
            (*s).ways.iter().find(|w| w.shape == str_shape && w.mshape == (*m).shape() && (*m).slots()[w.mslot as usize] == w.holder).map(|w| w.value)
        }
    }

    /// Resolves `key` through metatable `meta`'s `__index` tables and caches the answer in `s`,
    /// with every table walked past `meta` watching it (the cell, for a cell's site). None: the
    /// chain is not cacheable (a function, a dictionary metatable, too long).
    fn fill_inherited(&mut self, shape: *const Shape, slot: u32, meta: *mut Table, key: *mut Str, s: *mut Site, cell: *mut u64) -> Option<Value> {
        // SAFETY: the metatables and `__index` tables are live; shapes permanent.
        unsafe {
            let index = self.name(Name::Index);
            let m = &*meta;
            let mslot = Shape::find(m.shape(), index);
            if (*m.shape()).dict || mslot == NO_SLOT {
                return None;
            }
            // Each table is watched as the walk reaches it: one the walk then rejects only
            // costs a spurious revert.
            let dep = if cell.is_null() { Dep::Site(s) } else { Dep::Cell(cell) };
            let holder = m.slots()[mslot as usize];
            let mut h = holder;
            let mut steps = 0;
            let value = loop {
                steps += 1;
                if !h.is(TAG_TABLE) || steps > MAX_CHAIN {
                    return None;
                }
                let ht = h.as_ptr::<Table>();
                (*ht).watch(dep);
                let v = (*ht).get_str(key);
                if !v.is_nil() || (*ht).meta().is_null() {
                    break v;
                }
                (*(*ht).meta()).watch(dep);
                h = (*(*ht).meta()).get_str(index);
                if h.is_nil() {
                    break Value::NIL;
                }
            };
            (*s).fill(Way { shape, slot, mslot, mshape: m.shape(), holder, value });
            Some(value)
        }
    }

    coded_prim! {
        /// `t.key = v` for a cached op whose fast path missed; fills site `s`.
        #[cold]
        fn set_field => set_field_typed(&mut self, t: Value, key: *mut Str, v: Value, s: *mut Site) -> Result<(), ()> {
            let kv = Value::ptr(TAG_STR, key);
            if !t.is(TAG_TABLE) {
                return self.newindex_typed(t, kv, v, Grow::Create);
            }
            let tp = tab(t);
            let (before, meta) = (tp.shape(), tp.meta());
            // SAFETY: metatables are live; shapes permanent.
            let mshape = unsafe {
                if meta.is_null() {
                    std::ptr::null()
                } else if !(*(*meta).shape()).dict && Shape::find((*meta).shape(), self.name(Name::NewIndex)) == NO_SLOT {
                    (*meta).shape()
                } else {
                    return self.newindex_typed(t, kv, v, Grow::Create);
                }
            };
            // SAFETY: `before` is a live, permanent shape.
            let slot = unsafe { Shape::find(before, key) };
            // SAFETY: `tp` is a live table and `key` a live string.
            unsafe { tp.set_str(&mut self.heap, key, v, Grow::Create) };
            // SAFETY: shapes are permanent; `s` is a site of the running function.
            unsafe {
                if (*before).dict {
                    Self::fill_dict(tp, kv, s);
                    return Ok(());
                }
                let next = if slot != NO_SLOT {
                    std::ptr::null()
                } else if !(*tp.shape()).dict && Shape::len(tp.shape()) == Shape::len(before) + 1 {
                    tp.shape()
                } else {
                    return Ok(());
                };
                let slot = if slot == NO_SLOT { Shape::len(before) as u32 } else { slot };
                let mut store = Site::EMPTY;
                store.ways[0] = Way { shape: before, slot, mshape, ..Way::EMPTY };
                store.next = next;
                *s = store;
            }
            Ok(())
        }
    }
}
