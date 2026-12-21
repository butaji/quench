//! Table prims: string keys through an inline-cache site, integer keys through the array part,
//! constructors and `#`, and their runtime fallbacks.

use crate::vm::abi::coded_prim;
use crate::heap::shape::{NO_SLOT, Shape};
use crate::heap::str::Str;
use crate::heap::table::Table;
use crate::value::{TAG_TABLE, Value};
use crate::vm::{Name, Vm};

/// `t[k]` for a string key through the VM's direct-mapped shape/key slot cache.
#[inline(always)]
pub(crate) extern "rust-preserve-none" fn str_get_cached(vm: &mut Vm, t: Value, k: Value) -> Value {
    if !t.is(TAG_TABLE) {
        return Value::NIL;
    }
    // SAFETY: a table value references a live table; a string value references a live string.
    let tab = unsafe { &*t.as_ptr::<Table>() };
    let shape = tab.shape();
    // SAFETY: shapes are permanent.
    if unsafe { (*shape).dict } {
        return unsafe { tab.get_str(k.as_ptr::<Str>()) };
    }
    let sh = shape as usize;
    let kp = k.as_ptr::<Str>() as usize;
    let idx = (sh.rotate_left(7) ^ kp.rotate_left(3)) >> 4 & 511;
    let e = vm.str_cache[idx];
    let slot = if e.0 == sh && e.1 == kp {
        e.2
    } else {
        // SAFETY: `shape` and the key are live and permanent.
        let s = unsafe { Shape::find(shape, k.as_ptr::<Str>()) };
        vm.str_cache[idx] = (sh, kp, s);
        s
    };
    if slot == NO_SLOT {
        Value::NIL
    } else {
        // SAFETY: `slot` is a slot of the live shaped table's shape.
        unsafe { *tab.slots().get_unchecked(slot as usize) }
    }
}



impl Vm {

    /// A new table with room for `narr` array items and `nrec` fields.
    pub(crate) extern "rust-preserve-none" fn new_table(&mut self, narr: usize, nrec: usize) -> Value {
        self.heap.table_value(narr, nrec)
    }

    coded_prim! {
        /// Allocates a 4-slot JS instance with metatable `mts[ctor]`, calling `jf-fn-mt` on cold miss.
        fn js_alloc => js_alloc_typed(&mut self, ctor: Value, mts: Value) -> Result<Value, ()> {
            let mut mt = if mts.is(TAG_TABLE) { self.raw_get(mts, ctor) } else { Value::NIL };
            if !mt.is(TAG_TABLE) {
                let f = self.get_global("jf-fn-mt");
                if f.is_nil() {
                    self.err = self.error_at("js-alloc: missing jf-fn-mt");
                    return Err(());
                }
                mt = self.call_mm(f, &[ctor])?;
            }
            let t = self.heap.table(0, 4);
            if mt.is(TAG_TABLE) {
                // SAFETY: `t` and `mt` are live tables.
                unsafe { (*t).set_meta(&mut self.heap.shapes, mt.as_ptr::<Table>()) };
            }
            Ok(Value::ptr(TAG_TABLE, t))
        }
    }

    /// R[a][first+j] = R[a+j] for j in 1 ..= n (n = 0: up to `mtop`).
    pub(crate) extern "rust-preserve-none" fn set_list(&mut self, base: *mut Value, a: usize, n: usize, first: usize) {
        // SAFETY: `mtop` ends the values when n = 0; R[a] holds the table its constructor made.
        unsafe {
            let n = if n == 0 { self.mtop.offset_from(base.add(a + 1)) as usize } else { n };
            let tp = &mut *(*base.add(a)).as_ptr::<Table>();
            for j in 1..=n {
                tp.set_int(&mut self.heap, (first + j) as i64, *base.add(a + j));
            }
        }
    }

    /// The item count of the Block `v`, for the `#` primitive body (`block_len`).
    pub(crate) extern "rust-preserve-none" fn block_len_raw(&mut self, v: Value) -> usize {
        self.block_len(v)
    }

    /// The metamethod of event `n` (a `Name`, as its index) of `v`, nil when it has none.
    pub(crate) extern "rust-preserve-none" fn metamethod_of(&mut self, v: Value, n: usize) -> Value {
        self.metamethod(v, Name::ALL[n])
    }

    coded_prim! {
        /// R[b] .. ... .. R[c].
        fn concat_regs => concat_regs_typed(&mut self, base: *mut Value, b: usize, c: usize) -> Result<Value, ()> {
            // SAFETY: registers b..=c of the frame.
            let vs = unsafe { std::slice::from_raw_parts(base.add(b), c + 1 - b) };
            self.concat(vs)
        }
    }
}
