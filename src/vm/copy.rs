//! A copy of an idle VM: every heap object of the VM made again in a new heap, with each pointer
//! renamed, and the roots (globals, pinned values, natives, the stack) renamed the same way. A
//! template realm is loaded once; each lease is a copy of it, which starts from the realm's state
//! without running the installers again. The copy's functions are untranslated: they translate at
//! their first call, as a loaded program's do.

use super::Vm;
use crate::hash::FastMap;
use crate::heap::Heap;
use crate::heap::func::Func;
use crate::heap::str::Str;
use crate::heap::table::Table;
use crate::value::{TAG_BIGINT, TAG_FUNC, TAG_STR, TAG_TABLE, Value};
use crate::vm::fun::Fun;

/// `v` with its heap reference renamed through `map` (a value without one is itself).
fn rename(map: &FastMap<usize, usize>, v: Value) -> Value {
    match v.tag() {
        TAG_STR | TAG_TABLE | TAG_FUNC | TAG_BIGINT => {
            let new = *map.get(&(v.payload() as usize)).unwrap_or_else(|| panic!("copy: an unmapped object {:#x}", v.payload()));
            Value::ptr(v.tag(), new as *const u8)
        }
        _ => v,
    }
}

/// `v` renamed, or nil when its object is not in `map` (a stale stack slot of an idle VM).
fn rename_or_nil(map: &FastMap<usize, usize>, v: Value) -> Value {
    match v.tag() {
        TAG_STR | TAG_TABLE | TAG_FUNC | TAG_BIGINT => map.get(&(v.payload() as usize)).map_or(Value::NIL, |&new| Value::ptr(v.tag(), new as *const u8)),
        _ => v,
    }
}

impl Vm {
    /// A copy of this VM, which must be idle: no running frame, no open upvalue, no scoped root,
    /// no native compile in progress. The copy shares no object with this VM.
    pub(crate) fn duplicate(&self) -> Vm {
        assert!(self.ci == self.cis && self.open.is_empty() && self.depth == 0 && self.nested == 0, "a VM is copied only when idle");
        assert!(self.host.records.is_none(), "a VM with live scratch records is not copied");
        assert!(self.host.prim_builders.idle(), "a VM with a prototype under construction is not copied");
        // Every object of the VM is renamed once: the map is sized for them all, so it never grows.
        let objects = self.heap.strs.len() + self.heap.bigints.len() + self.heap.tables.iter().count() + self.heap.funcs.iter().count() + self.heap.upvals.iter().count() + self.heap.funs.len();
        let mut map: FastMap<usize, usize> = FastMap::with_capacity_and_hasher(2 * objects, Default::default());
        let mut heap = Heap::new();
        // Strings and big integers first: every other object refers to them.
        for s in self.heap.strs.iter() {
            // SAFETY: the interner holds live strings of this heap.
            let (bytes, fixed, sym) = unsafe { (Str::bytes(s), (*s).fixed, (*s).sym) };
            let n = heap.str(bytes);
            // SAFETY: just interned, live.
            unsafe {
                (*n).fixed = fixed;
                (*n).sym = sym;
            }
            map.insert(s as usize, n as usize);
        }
        for &b in self.heap.bigints.values() {
            // SAFETY: a live big integer of this heap.
            let v = unsafe { (*b).v };
            map.insert(b as usize, heap.bigint(v).as_ptr::<u8>() as usize);
        }
        heap.shapes = self.heap.shapes.duplicate(&mut map);
        for t in self.heap.tables.iter() {
            // SAFETY: a live table of this heap; the copy is renamed below.
            let n = unsafe { heap.table_copy(t) };
            map.insert(t as usize, n as usize);
        }
        for f in self.heap.funcs.iter() {
            // SAFETY: a live function of this heap.
            let (nup, native) = unsafe { ((*f).nup(), (*f).native) };
            let n = heap.func(std::ptr::null(), None, nup);
            // SAFETY: just made, its native index as the source's.
            unsafe { (*n).native = native };
            map.insert(f as usize, n as usize);
        }
        for u in self.heap.upvals.iter() {
            map.insert(u as usize, heap.upval(std::ptr::null_mut()) as usize);
        }
        for &f in &self.heap.funs {
            // SAFETY: a live prototype of this heap.
            let src = unsafe { &*f };
            let consts: Box<[Value]> = src.consts.iter().map(|&k| rename(&map, k)).collect();
            let n = src.duplicate(consts);
            map.insert(f as usize, n as usize);
            heap.funs.push(n);
        }
        // Every object now has its copy: rename the pointers the copies hold.
        for &f in &self.heap.funs {
            // SAFETY: both are live: the copy was made above.
            unsafe {
                let n = &mut *(map[&(f as usize)] as *mut Fun);
                n.protos = (*f).protos.iter().map(|&p| map[&(p as usize)] as *const Fun).collect();
            }
        }
        for t in self.heap.tables.iter() {
            // SAFETY: as above; the copy is a `duplicate` of `t`, renamed once.
            unsafe {
                let rn = |v| rename(&map, v);
                let ptr = |a: usize| map[&a];
                Table::rename(map[&(t as usize)] as *mut Table, &*t, &rn, &ptr);
            }
        }
        for f in self.heap.funcs.iter() {
            // SAFETY: as above.
            unsafe {
                let n = &mut *(map[&(f as usize)] as *mut Func);
                if !(*f).fun.is_null() {
                    n.fun = map[&((*f).fun as usize)] as *const Fun;
                }
                for i in 0..(*f).nup() {
                    n.set_upval(i, map[&((*f).upval(i) as usize)] as *mut _);
                }
            }
        }
        for u in self.heap.upvals.iter() {
            // SAFETY: as above; an idle VM has no open upvalue.
            unsafe {
                let n = &mut *(map[&(u as usize)] as *mut crate::heap::func::UpVal);
                n.copy_closed(&*u, &|v| rename(&map, v));
            }
        }
        for (&old, data) in self.heap.finalizers.iter() {
            if let Some(&new) = map.get(&old) {
                heap.finalizers.insert(new, std::sync::Arc::clone(data));
            }
        }
        heap.allocs = self.heap.allocs;
        heap.threshold = self.heap.threshold;
        heap.heap_limit = self.heap.heap_limit;
        // The reservations of the last copy dropped, when there is one: a copy's are zeroed on drop.
        let (stack, cis) = super::SPARE.with(|s| s.take()).unwrap_or_else(|| (super::reserve(super::STACK_SLOTS), super::reserve(super::FRAMES)));
        let mut vm = Vm::bare_in(stack, cis);
        vm.copied = true;
        vm.heap = heap;
        let used = self.index_of(self.hwm);
        for i in 0..used {
            // SAFETY: slots below the high-water mark lie in both stacks.
            unsafe { *vm.stack.add(i) = rename_or_nil(&map, *self.stack.add(i)) };
        }
        vm.hwm = vm.slot(used);
        vm.mtop = vm.slot(self.index_of(self.mtop));
        vm.free = vm.slot(self.index_of(self.free));
        vm.calls = self.calls;
        vm.globals = map[&(self.globals as usize)] as *mut Table;
        let opt = |p: *mut Table| if p.is_null() { p } else { map[&(p as usize)] as *mut Table };
        vm.string_meta = opt(self.string_meta);
        vm.func_meta = opt(self.func_meta);
        vm.num_meta = opt(self.num_meta);
        vm.names = self.names.iter().map(|&s| map[&(s as usize)] as *mut Str).collect();
        vm.natives = self.natives.iter().map(|(&f, &v)| (f, rename(&map, v))).collect();
        vm.pinned = self.pinned.iter().map(|&v| rename(&map, v)).collect();
        vm.err = rename(&map, self.err);
        vm.block_strs = self.block_strs.iter().map(|&v| rename(&map, v)).collect();
        vm.kernel = self.kernel.iter().map(|&v| rename(&map, v)).collect();
        vm.blocks = self.blocks.clone();
        vm.host.output = rename(&map, self.host.output);
        vm.host.prim_roots = rename(&map, self.host.prim_roots);
        vm.host.program_entries = self.host.program_entries.map(|v| rename(&map, v));
        vm.host.defs = self.host.defs.clone();
        vm.host.code_from = self.host.code_from;
        vm.host.installed = self.host.installed.clone();
        vm.host.js_sab = self.host.js_sab.as_ref().map(|r| Box::new((**r).clone()));
        if let Some(k) = self.host.js_fast_keys {
            vm.host.js_fast_keys = Some(k.renamed(|v| rename(&map, v)));
        }
        for (slot, &p) in self.host.programs.iter().enumerate() {
            if p.is_null() {
                continue;
            }
            let (owner, copy) = crate::qc::native::duplicate_program(slot, p, &|v| rename(&map, v)).unwrap_or_else(|| panic!("native program {slot} has no copy"));
            vm.host.programs[slot] = copy;
            vm.host.copies.push(owner);
        }
        vm
    }
}
