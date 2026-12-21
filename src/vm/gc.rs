//! Collection: the roots are the live stack, the open upvalues, the globals, the string metatable,
//! the pinned and scoped roots and the error in flight. A loaded prototype is not a root: it lives
//! while a closure of it, or of a prototype nested in it, is reachable (`heap::gc`). A collection
//! runs only at a safe point of the dispatch (an allocating instruction or a native's return), where
//! every live value is in one of them.

use super::Vm;
use crate::value::{TAG_TABLE, Value};

impl Vm {
    /// Collects if the heap has grown past its threshold.
    #[inline(always)]
    pub(crate) fn gc_point(&mut self) {
        if self.gc_due() {
            self.collect();
        }
    }

    #[cold]
    pub extern "rust-preserve-none" fn collect(&mut self) {
        // SAFETY: the running frame is live; the stack below its extent is initialized.
        let extent = self.frame_top().max(self.mtop).max(self.free);
        let mut m = self.heap.take_marker();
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
        if let Some(records) = &self.host.records { records.roots(&mut m); }
        m.values(&self.pinned);
        self.scoped[..self.depth].iter().for_each(|seg| m.values(seg));
        m.values(&self.block_strs);
        self.natives.values().for_each(|&v| m.value(v));
        m.value(self.err);
        m.drain();
        self.heap.put_marker(m);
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

    #[test]
    fn shape_flood_stays_bounded() {
        let mut vm = Vm::new();
        let before = vm.heap.shapes.len();
        for i in 0..5_000 {
            let t = vm.table();
            let k = vm.string(format!("k{i}").as_bytes());
            vm.set(t, k, crate::value::Value::int(i)).expect("set");
        }
        vm.collect();
        let grew = vm.heap.shapes.len() - before;
        assert!(grew <= crate::heap::shape::MAX_ROOT_TRANSITIONS + 1, "shape flood grew Shapes by {grew}");
    }

    #[test]
    fn ephemeral_strings_are_collected() {
        let mut vm = lua_vm();
        let chunk = load(&mut vm, b"for i = 1, 10000 do local _ = 'tmp_' .. i end", "chunk").unwrap_or_else(|e| panic!("load: {e:?}"));
        vm.call(chunk, &[]).unwrap_or_else(|e| panic!("call: {e:?}"));
        vm.collect();
        assert!(vm.heap.strs.len() < 2_000, "{} strings still alive", vm.heap.strs.len());
    }

    #[test]
    fn gc_reuses_mark_worklists() {
        let mut vm = lua_vm();
        let chunk = load(&mut vm, b"return function(x) return x + 1 end", "chunk").unwrap_or_else(|e| panic!("load: {e:?}"));
        let closure = vm.call(chunk, &[]).unwrap_or_else(|e| panic!("call: {e:?}"))[0];
        vm.root_forever(closure);
        vm.collect();
        let (gray_cap, funs_cap) = (vm.heap.mark_gray.capacity(), vm.heap.mark_funs.capacity());
        let (gray_ptr, funs_ptr) = (vm.heap.mark_gray.as_ptr(), vm.heap.mark_funs.as_ptr());
        assert!(gray_cap > 0 && funs_cap > 0, "expected capacities > 0, got gray={gray_cap} funs={funs_cap}");
        assert!(vm.heap.mark_gray.is_empty() && vm.heap.mark_funs.is_empty(), "worklists must be drained");
        vm.collect();
        assert_eq!(vm.heap.mark_gray.capacity(), gray_cap);
        assert_eq!(vm.heap.mark_funs.capacity(), funs_cap);
        assert_eq!(vm.heap.mark_gray.as_ptr(), gray_ptr);
        assert_eq!(vm.heap.mark_funs.as_ptr(), funs_ptr);
    }

    #[test]
    fn ephemeron_weak_table_collects_dead_keys() {
        let mut vm = Vm::new();
        let wt = vm.table();
        unsafe { (*wt.as_ptr::<Table>()).weak_keys = true };
        vm.root_forever(wt);

        let live_key = vm.table();
        vm.root_forever(live_key);
        let live_val = vm.table();
        vm.set(wt, live_key, live_val).expect("set live");

        let dead_key = vm.table();
        let dead_val = vm.table();
        vm.set(wt, dead_key, dead_val).expect("set dead");

        vm.collect();
        // Live key keeps its value alive even though `live_val` is only reachable via `wt`.
        assert_eq!(vm.get(wt, live_key), live_val);
        // Dead key was collected and its weak entry cleared.
        let mut live_entries = 0;
        unsafe {
            for &(k, v) in (*wt.as_ptr::<Table>()).hash().ents() {
                if !k.is_nil() && !v.is_nil() {
                    live_entries += 1;
                }
            }
        }
        assert_eq!(live_entries, 1, "expected only the live key's entry to remain");
    }

    #[test]
    fn table_finalizer_drops_when_table_is_collected() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct Marker(Arc<AtomicUsize>);
        impl Drop for Marker {
            fn drop(&mut self) { self.0.fetch_add(1, Ordering::SeqCst); }
        }
        let mut vm = Vm::new();
        let dropped = Arc::new(AtomicUsize::new(0));
        {
            let t = vm.table();
            vm.set_finalizer(t, Marker(Arc::clone(&dropped)));
        }
        vm.collect();
        assert_eq!(dropped.load(Ordering::SeqCst), 1, "the finalizer must run when its table is swept");
    }

    #[test]
    fn ephemeron_chain_resolves_in_one_collection() {
        let mut vm = Vm::new();
        let wt = vm.weak_table();
        let head = vm.table();
        vm.root_forever(wt);
        vm.root_forever(head);
        let mut key = head;
        let mut chain = Vec::new();
        for _ in 0..2000 {
            let val = vm.table();
            vm.set(wt, key, val).expect("weak map entry");
            chain.push((key, val));
            key = val;
        }
        vm.collect();
        for (k, v) in &chain {
            assert_eq!(vm.get(wt, *k), *v, "a marked key must retain its ephemeron value");
        }
    }

    #[test]
    fn watchers_do_not_duplicate() {
        let mut vm = Vm::new();
        let holder = vm.table();
        let target = vm.table();
        let key = vm.string(b"x");
        vm.depend(holder, target, key, crate::value::Value::NIL).expect("dep 1");
        vm.depend(holder, target, key, crate::value::Value::NIL).expect("dep 2");
        let len = unsafe { (*holder.as_ptr::<Table>()).watchers().len() };
        assert_eq!(len, 1, "duplicate watcher should not be pushed");
    }

    #[test]
    fn heap_limit_detects_overrun() {
        let mut vm = Vm::new();
        assert!(!vm.heap.over_limit());
        vm.heap.set_heap_limit(1);
        assert!(vm.heap.over_limit());
        vm.heap.set_heap_limit(0);
        assert!(!vm.heap.over_limit());
    }
}
