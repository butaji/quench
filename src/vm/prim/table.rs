//! Table prims: string keys through an inline-cache site, integer keys through the array part,
//! constructors and `#`, and their runtime fallbacks.

use crate::heap::str::Str;
use crate::heap::table::Table;
use crate::proto::slot;
use crate::value::{TAG_BLOCK, TAG_STR, TAG_TABLE, Value};
use crate::vm::site::Site;
use crate::vm::{Name, Vm};

// The site's two ways (vm/site.rs): the hot prims check way 0 (and the dictionary entry it may
// hold); the `*_alt` prims check way 1, which the op's cold handler tries before the runtime.

/// Way 1 hit at site `s`: it becomes way 0 (the monomorphic entry the hot prims check first).
pub(crate) fn promote(s: *mut Site) {
    // SAFETY: `s` is a live site of the running function.
    unsafe { (*s).promote() };
}

/// The raw value of the string key `k` in table `t` (nil when absent): `Table::get_str`.
#[inline(always)]
pub(crate) fn str_get(t: Value, k: Value) -> Value {
    // SAFETY: a table value references a live table; a string value references a live string.
    unsafe { (*t.as_ptr::<Table>()).get_str(k.as_ptr()) }
}


/// `#t` for a table without a metatable (its border).
#[inline(always)]
pub(crate) fn len_raw(v: Value) -> Option<Value> {
    if !v.is(TAG_TABLE) {
        return None;
    }
    // SAFETY: a table value references a live table.
    let tp = unsafe { &*v.as_ptr::<Table>() };
    tp.meta().is_null().then(|| Value::int(tp.len() as i64))
}

impl Vm {

    /// A new table with room for `narr` array items and `nrec` fields.
    pub(crate) fn new_table(&mut self, narr: usize, nrec: usize) -> Value {
        self.heap.table_value(narr, nrec)
    }

    /// R[a][first+j] = R[a+j] for j in 1 ..= n (n = 0: up to `mtop`).
    pub(crate) fn set_list(&mut self, base: *mut Value, a: usize, n: usize, first: usize) {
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
    pub(crate) fn len(&mut self, v: Value) -> Result<Value, ()> {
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
    }

    /// R[b] .. ... .. R[c].
    pub(crate) fn concat_regs(&mut self, base: *mut Value, b: usize, c: usize) -> Result<Value, ()> {
        // SAFETY: registers b..=c of the frame.
        let vs = unsafe { std::slice::from_raw_parts(base.add(b), c + 1 - b) };
        self.concat(vs)
    }
}
