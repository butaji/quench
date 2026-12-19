//! Collection: the roots are the live stack, the open upvalues, the globals, the string metatable,
//! the pinned and scoped roots, the error in flight and the constants of every loaded prototype. A collection runs
//! only at a safe point of the dispatch (an allocating instruction or a native's return), where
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
        // SAFETY: loaded prototypes are permanent.
        self.funs.iter().for_each(|&f| m.values(unsafe { &(*f).consts }));
        m.drain();
        self.heap.sweep();
    }
}
