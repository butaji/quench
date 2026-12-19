//! Collection: the roots are the live stack, the open upvalues, the globals, the string metatable,
//! the pinned and scoped roots and the error in flight. A loaded prototype is not a root: it lives
//! while a closure of it, or of a prototype nested in it, is reachable (`heap::gc`). A collection
//! runs only at a safe point of the dispatch (an allocating instruction or a native's return), where
//! every live value is in one of them.

use super::Vm;
use crate::heap::gc::Marker;
use crate::value::{TAG_TABLE, Value};

impl Vm {
    /// Collects if the heap has grown past its threshold.
    #[inline(always)]
    pub(crate) fn gc_point(&mut self) {
        if self.gc_due() {
            self.collect();
        }
    }

    /// The collector is due: the heap grew past its threshold.
    #[inline(always)]
    pub(crate) fn gc_due(&self) -> bool {
        self.heap.gc_due()
    }

    #[cold]
    pub fn collect(&mut self) {
        // SAFETY: the running frame is live; the stack below its extent is initialized.
        let extent = self.frame_top().max(self.mtop).max(self.free);
        let mut m = Marker::default();
        // SAFETY: `extent` is within the slots written since the last collection or below.
        unsafe {
            m.values(std::slice::from_raw_parts(self.stack, extent.offset_from(self.stack) as usize));
            let mut p = extent;
            while p < self.hwm {
                *p = Value::NIL;
                p = p.add(1);
            }
        }
        self.hwm = extent;
        // SAFETY: open upvalues are live while their variables are.
        self.open.iter().for_each(|&u| unsafe { m.upval(u) });
        m.value(Value::ptr(TAG_TABLE, self.globals));
        if !self.string_meta.is_null() {
            m.value(Value::ptr(TAG_TABLE, self.string_meta));
        }
        if !self.func_meta.is_null() {
            m.value(Value::ptr(TAG_TABLE, self.func_meta));
        }
        if !self.num_meta.is_null() {
            m.value(Value::ptr(TAG_TABLE, self.num_meta));
        }
        m.values(&self.pinned);
        self.scoped[..self.depth].iter().for_each(|seg| m.values(seg));
        m.values(&self.block_strs);
        self.natives.values().for_each(|&v| m.value(v));
        m.value(self.err);
        m.drain();
        self.heap.sweep();
    }
}

#[cfg(test)]
mod tests {
    use crate::heap::table::Table;
    use crate::lua::load::{install, load};
    use crate::vm::Vm;

    /// A VM with the Lua compiler installed.
    fn lua_vm() -> Vm {
        let mut vm = Vm::new();
        install(&mut vm).unwrap_or_else(|e| panic!("{e}"));
        vm
    }

    #[test]
    fn loaded_chunks_are_freed_once_unreachable() {
        let mut vm = lua_vm();
        for _ in 0..10_000 {
            let f = load(&mut vm, b"local t = {1, 2, 3}; return #t", "chunk").unwrap_or_else(|e| panic!("load: {e:?}"));
            vm.call(f, &[]).unwrap_or_else(|e| panic!("call: {e:?}"));
            vm.collect();
        }
        assert!(vm.heap.funs.len() < 100, "{} loaded functions are alive", vm.heap.funs.len());
    }

    #[test]
    fn a_closure_outlives_its_unreachable_chunk() {
        let mut vm = lua_vm();
        let before = vm.heap.funs.len();
        let chunk = load(&mut vm, b"local s = 'kept'; return function() return s .. '!' end", "chunk").unwrap_or_else(|e| panic!("load: {e:?}"));
        let closure = vm.call(chunk, &[]).unwrap_or_else(|e| panic!("call: {e:?}"))[0];
        vm.root_forever(closure);
        vm.collect();
        // The chunk's own prototype is dead; the closure's prototype, nested in it, lives.
        assert_eq!(vm.heap.funs.len(), before + 1);
        let r = vm.call(closure, &[]).unwrap_or_else(|e| panic!("call: {e:?}"));
        assert_eq!(vm.str_bytes(r[0]).map(<[u8]>::to_vec), Some(b"kept!".to_vec()));
    }

    #[test]
    fn freed_chunks_leave_no_dependents_behind() {
        let mut vm = lua_vm();
        // `base` is a long-lived holder: each chunk's inline cache for `o.x` watches it, through
        // the metatable `shared` shares with every chunk.
        let setup = load(&mut vm, b"base = {}; shared = setmetatable({}, {__index = base}); return base", "setup").unwrap_or_else(|e| panic!("load: {e:?}"));
        let base = vm.call(setup, &[]).unwrap_or_else(|e| panic!("call: {e:?}"))[0];
        vm.root_forever(base);
        for _ in 0..10_000 {
            let f = load(&mut vm, b"local o = setmetatable({}, getmetatable(shared)); return o.x", "chunk").unwrap_or_else(|e| panic!("load: {e:?}"));
            vm.call(f, &[]).unwrap_or_else(|e| panic!("call: {e:?}"));
            vm.collect();
        }
        let mut live: Vec<(usize, usize)> = vm.heap.funs.iter().map(|&f| unsafe { (*f).code_range() }).collect();
        live.sort_unstable();
        // SAFETY: `base` is a live table, rooted for the VM's life.
        let deps = unsafe { (*base.as_ptr::<Table>()).watchers() };
        assert!(deps.iter().all(|d| d.in_code(&live)), "a dependent of a long-lived table points at freed code");
    }
}
