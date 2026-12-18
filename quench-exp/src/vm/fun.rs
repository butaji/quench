//! A loaded prototype: the code, and one buffer holding the inline-cache sites followed by the
//! constants, so a frame's single `k` pointer reaches both (site `d` is just below the constants).
//! Loaded prototypes are permanent; their constants are roots of the collector.

use std::alloc::{Layout, alloc, dealloc};

use super::site::Site;
use crate::op::{COUNT, Ins};
use crate::proto::{Proto, UpvalDesc, VarKind, VarNote};
use crate::value::Value;

pub struct Fun {
    pub code: Box<[Ins]>,
    /// The constants; the sites are below them (`site`).
    pub k: *mut Value,
    nk: usize,
    nsites: usize,
    pub protos: Box<[*const Fun]>,
    pub upvals: Box<[UpvalDesc]>,
    pub params: usize,
    pub vararg: bool,
    pub regs: usize,
    pub lines: Vec<u32>,
    /// The operand descriptions, in pc order (`describe`).
    pub notes: Box<[VarNote]>,
    pub name: String,
    /// The chunk's display name: the prefix of messages from this code.
    pub source: String,
}

fn layout(nsites: usize, nk: usize) -> Layout {
    let sites = Layout::array::<Site>(nsites).expect("sites");
    sites.extend(Layout::array::<Value>(nk).expect("constants")).expect("constant buffer").0.pad_to_align()
}

/// Site `d` of the function whose constants are at `k`.
#[inline(always)]
pub fn site(k: *const Value, d: usize) -> *mut Site {
    // SAFETY: the compiler names only sites the function has (`Proto::sites`), all below `k`.
    unsafe { (k as *mut Site).sub(d + 1) }
}

impl Fun {
    /// Loads `p` and its nested prototypes; each made `Fun` is also passed to `keep`.
    pub fn load(p: Box<Proto>, keep: &mut dyn FnMut(*mut Fun)) -> *mut Fun {
        let p = *p;
        assert!(p.code.iter().all(|i| (i.code() as usize) < COUNT), "{}: unknown opcode", p.name);
        let (nsites, nk) = (usize::from(p.sites), p.consts.len());
        let lay = layout(nsites, nk);
        // SAFETY: the buffer is written in full (sites, then constants) before any use; a
        // zero-size layout is never allocated.
        let k = unsafe {
            let buf = if lay.size() == 0 { lay.align() as *mut u8 } else { alloc(lay) };
            assert!(!buf.is_null(), "out of memory");
            let sites = buf.cast::<Site>();
            for i in 0..nsites {
                sites.add(i).write(Site::EMPTY);
            }
            let k = sites.add(nsites).cast::<Value>();
            std::ptr::copy_nonoverlapping(p.consts.as_ptr(), k, nk);
            k
        };
        let protos = p.protos.into_iter().map(|c| Fun::load(c, keep) as *const Fun).collect();
        let f = Box::into_raw(Box::new(Fun {
            code: p.code.into_boxed_slice(),
            k,
            nk,
            nsites,
            protos,
            upvals: p.upvals.into_boxed_slice(),
            params: usize::from(p.params),
            vararg: p.vararg,
            regs: usize::from(p.regs),
            lines: p.lines,
            notes: p.notes.into_boxed_slice(),
            name: p.name,
            source: p.source,
        }));
        keep(f);
        f
    }
    pub fn consts(&self) -> &[Value] {
        // SAFETY: `nk` constants at `k` (`load`).
        unsafe { std::slice::from_raw_parts(self.k, self.nk) }
    }
    /// The source line of the instruction before `pc` (a saved resume point), 0 when unknown.
    pub fn line_before(&self, pc: *const Ins) -> u32 {
        self.at_before(pc).and_then(|i| self.lines.get(i)).copied().unwrap_or(0)
    }
    /// The description of operand `slot` of the instruction before `pc`, if the compiler named it.
    pub fn describe(&self, pc: *const Ins, slot: u8) -> Option<(VarKind, &str)> {
        let at = self.at_before(pc)? as u32;
        let i = self.notes.partition_point(|n| n.pc < at);
        self.notes[i..].iter().take_while(|n| n.pc == at).find(|n| n.slot == slot).map(|n| (n.kind, n.name.as_str()))
    }
    /// The index of the instruction before `pc`.
    fn at_before(&self, pc: *const Ins) -> Option<usize> {
        // SAFETY: a saved pc is inside or one past this function's code.
        let at = unsafe { pc.offset_from(self.code.as_ptr()) } as usize;
        at.checked_sub(1)
    }
}

impl Drop for Fun {
    fn drop(&mut self) {
        let lay = layout(self.nsites, self.nk);
        if lay.size() != 0 {
            // SAFETY: the buffer `load` allocated with this layout.
            unsafe { dealloc((self.k as *mut Site).sub(self.nsites).cast::<u8>(), lay) }
        }
    }
}
