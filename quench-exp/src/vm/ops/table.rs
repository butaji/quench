//! Table access: the cached string-key ops (fields, globals, methods), integer-key access through
//! the array part, constructors and `#`.

use crate::proto::slot;
use crate::vm::prim;
use super::{handler, next, reg, set, step};
use crate::heap::str::Str;
use crate::heap::table::{Grow, Table};
use crate::value::{TAG_BLOCK, TAG_STR, TAG_TABLE, Value};
use crate::vm::Vm;
use crate::vm::site::Site;



#[inline(always)]
fn key_str(v: Value) -> *mut Str {
    v.as_ptr::<Str>()
}

impl Vm {
    #[inline(always)]
    fn globals_value(&self) -> Value {
        Value::ptr(TAG_TABLE, self.globals)
    }
    fn get_into(&mut self, base: *mut Value, a: usize, t: Value, key: Value, s: *mut Site) -> Result<(), ()> {
        let v = self.index_str(t, key_str(key), s)?;
        super::set(base, a, v);
        Ok(())
    }
    fn index_into(&mut self, base: *mut Value, a: usize, t: Value, key: Value) -> Result<(), ()> {
        let v = self.index(t, key)?;
        super::set(base, a, v);
        Ok(())
    }
}

handler!(op_getglobal, GetGlobal, |vm, pc, base, i| {
    match prim::field_get(vm.globals_value(), i.site()) {
        Some(v) => set(base, i.a(), v),
        None => step!(vm, pc, base, i => vm.get_into(base, i.a(), vm.globals_value(), i.konst(OP), i.site())),
    }
    next!(vm, pc, base)
});

handler!(op_setglobal, SetGlobal, |vm, pc, base, i| {
    if !prim::field_set(vm, vm.globals_value(), i.site(), reg(base, i.a())) {
        step!(vm, pc, base, i => vm.set_field(vm.globals_value(), key_str(i.konst(OP)), reg(base, i.a()), i.site()))
    }
    next!(vm, pc, base)
});

handler!(op_getfield, GetField, |vm, pc, base, i| {
    match prim::field_get(reg(base, i.b()), i.site()) {
        Some(v) => set(base, i.a(), v),
        None => step!(vm, pc, base, i => vm.get_into(base, i.a(), reg(base, i.b()), i.konst(OP), i.site())),
    }
    next!(vm, pc, base)
});

handler!(op_self, SelfOp, |vm, pc, base, i| {
    let t = reg(base, i.b());
    set(base, i.a() + 1, t);
    match prim::field_get(t, i.site()) {
        Some(v) => set(base, i.a(), v),
        None => step!(vm, pc, base, i => vm.get_into(base, i.a(), reg(base, i.a() + 1), i.konst(OP), i.site())),
    }
    next!(vm, pc, base)
});

handler!(op_setfield, SetField, |vm, pc, base, i| {
    if !prim::field_set(vm, reg(base, i.a()), i.site(), reg(base, i.c())) {
        step!(vm, pc, base, i => vm.set_field(reg(base, i.a()), key_str(i.konst(OP)), reg(base, i.c()), i.site()))
    }
    next!(vm, pc, base)
});


handler!(op_getindex, GetIndex, |vm, pc, base, i| {
    match prim::index_get(reg(base, i.b()), reg(base, i.c())) {
        Some(v) => set(base, i.a(), v),
        None => step!(vm, pc, base, i => vm.index_into(base, i.a(), reg(base, i.b()), reg(base, i.c()))),
    }
    next!(vm, pc, base)
});

handler!(op_getindexi, GetIndexI, |vm, pc, base, i| {
    match prim::index_get(reg(base, i.b()), Value::int(i.sc())) {
        Some(v) => set(base, i.a(), v),
        None => step!(vm, pc, base, i => vm.index_into(base, i.a(), reg(base, i.b()), Value::int(i.sc()))),
    }
    next!(vm, pc, base)
});

handler!(op_setindex, SetIndex, |vm, pc, base, i| {
    if !prim::index_set(vm, reg(base, i.a()), reg(base, i.b()), reg(base, i.c())) {
        step!(vm, pc, base, i => vm.newindex(reg(base, i.a()), reg(base, i.b()), reg(base, i.c()), Grow::Follow))
    }
    next!(vm, pc, base)
});

handler!(op_setindexi, SetIndexI, |vm, pc, base, i| {
    if !prim::index_set(vm, reg(base, i.a()), Value::int(i.sb()), reg(base, i.c())) {
        step!(vm, pc, base, i => vm.newindex(reg(base, i.a()), Value::int(i.sb()), reg(base, i.c()), Grow::Follow))
    }
    next!(vm, pc, base)
});

handler!(op_newtable, NewTable, |vm, pc, base, i| {
    step!(vm, pc, base, i => {
        let t = vm.heap.table_value(i.b(), i.c());
        set(base, i.a(), t);
        vm.gc_point();
        Ok(())
    })
});

impl Vm {
    fn set_list(&mut self, base: *mut Value, a: usize, n: usize, first: usize) -> Result<(), ()> {
        // SAFETY: `mtop` ends the values when n = 0.
        let n = if n == 0 { unsafe { self.mtop.offset_from(base.add(a + 1)) as usize } } else { n };
        let t = reg(base, a);
        // SAFETY: SetList's register holds the table its constructor made.
        let tp = unsafe { &mut *t.as_ptr::<Table>() };
        for j in 1..=n {
            self.heap.bytes += tp.set_int((first + j) as i64, reg(base, a + j));
        }
        Ok(())
    }
    fn len_into(&mut self, base: *mut Value, a: usize, v: Value) -> Result<(), ()> {
        let r = if v.is(TAG_STR) {
            // SAFETY: a string value references a live string.
            Value::int(i64::from(unsafe { (*v.as_ptr::<Str>()).len }))
        } else if v.is(TAG_BLOCK) {
            Value::int(self.block_len(v) as i64)
        } else {
            let h = self.metamethod(v, crate::vm::Name::Len);
            if !h.is_nil() {
                self.call_mm(h, &[v, v])?
            } else if v.is(TAG_TABLE) {
                // SAFETY: as above.
                Value::int(unsafe { (*v.as_ptr::<Table>()).len() } as i64)
            } else {
                self.err = self.error_at(&format!("attempt to get length of a {} value{}", self.type_of(v), self.varinfo(slot::OBJECT)));
                return Err(());
            }
        };
        set(base, a, r);
        Ok(())
    }
}

handler!(op_setlist, SetList, |vm, pc, base, i| {
    step!(vm, pc, base, i => vm.set_list(base, i.a(), i.b(), i.c()))
});

handler!(op_len, Len, |vm, pc, base, i| {
    let v = reg(base, i.b());
    if v.is(TAG_TABLE) {
        // SAFETY: a table value references a live table.
        let tp = unsafe { &*v.as_ptr::<Table>() };
        if tp.meta.is_null() {
            set(base, i.a(), Value::int(tp.len() as i64));
            next!(vm, pc, base)
        }
    }
    step!(vm, pc, base, i => vm.len_into(base, i.a(), reg(base, i.b())))
});
