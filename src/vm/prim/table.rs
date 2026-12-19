//! Table prims: string keys through an inline-cache site, integer keys through the array part,
//! constructors and `#`, and their runtime fallbacks.

use crate::vm::wire::{Out, encode};
use crate::heap::str::Str;
use crate::heap::table::Table;
use crate::proto::slot;
use crate::value::{TAG_BLOCK, TAG_STR, TAG_TABLE, Value};
use crate::vm::{Name, Vm};

/// The raw value of the string key `k` in table `t` (nil when absent): `Table::get_str`.
#[inline(always)]
pub(crate) extern "rust-preserve-none" fn str_get(t: Value, k: Value) -> Value {
    // SAFETY: a table value references a live table; a string value references a live string.
    unsafe { (*t.as_ptr::<Table>()).get_str(k.as_ptr()) }
}



impl Vm {

    /// A new table with room for `narr` array items and `nrec` fields.
    pub(crate) extern "rust-preserve-none" fn new_table(&mut self, narr: usize, nrec: usize) -> Value {
        self.heap.table_value(narr, nrec)
    }

    /// Allocates a 4-slot JS instance with metatable `mts[ctor]`, calling `jf-fn-mt` on cold miss.
    pub(crate) extern "rust-preserve-none" fn js_alloc(&mut self, ctor: Value, mts: Value, out: *mut Out<Value>) -> u64 {
        encode(out, || -> Result<Value, ()> {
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
                unsafe { (*t).set_meta(mt.as_ptr::<Table>()) };
            }
            Ok(Value::ptr(TAG_TABLE, t))
        })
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

    /// `#v` with every fallback: strings, `__len`, errors.
    #[cold]
    pub(crate) extern "rust-preserve-none" fn len(&mut self, v: Value, out: *mut Out<Value>) -> u64 {
        encode(out, || -> Result<Value, ()> {
            if v.is(TAG_STR) {
                // SAFETY: a string value references a live string.
                return Ok(Value::int(i64::from(unsafe { (*v.as_ptr::<Str>()).len })));
            }
            if v.is(TAG_BLOCK) {
                return Ok(Value::int(self.block_len(v) as i64));
            }
            let h = self.metamethod(v, Name::Len);
            if !h.is_nil() {
                return self.call_mm(h, &[v, v]);
            }
            if v.is(TAG_TABLE) {
                // SAFETY: as above.
                return Ok(Value::int(unsafe { (*v.as_ptr::<Table>()).len() } as i64));
            }
            self.err = self.error_at(&format!("attempt to get length of a {} value{}", self.type_of(v), self.varinfo(slot::OBJECT)));
            Err(())
        })
    }

    /// R[b] .. ... .. R[c].
    pub(crate) extern "rust-preserve-none" fn concat_regs(&mut self, base: *mut Value, b: usize, c: usize, out: *mut Out<Value>) -> u64 {
        encode(out, || -> Result<Value, ()> {
            // SAFETY: registers b..=c of the frame.
            let vs = unsafe { std::slice::from_raw_parts(base.add(b), c + 1 - b) };
            self.concat(vs)
        })
    }
}
