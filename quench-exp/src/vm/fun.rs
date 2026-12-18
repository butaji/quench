//! A loaded prototype: its threaded code (`code.rs`) with the constants and inline-cache sites in
//! the cells that use them. Loaded prototypes are permanent; their constants are roots of the
//! collector.

use super::code;
use crate::proto::{Proto, UpvalDesc};
use crate::value::Value;

pub struct Fun {
    pub code: Box<[u64]>,
    /// The word offset of each instruction's cell (and the code's end).
    starts: Box<[u32]>,
    pub consts: Box<[Value]>,
    pub protos: Box<[*const Fun]>,
    pub upvals: Box<[UpvalDesc]>,
    pub params: usize,
    pub vararg: bool,
    pub regs: usize,
    pub lines: Vec<u32>,
    pub name: String,
}

impl Fun {
    /// Loads `p` and its nested prototypes; each made `Fun` is also passed to `keep`.
    pub fn load(p: Box<Proto>, keep: &mut dyn FnMut(*mut Fun)) -> *mut Fun {
        let p = *p;
        let (code, starts) = code::translate(&p);
        let protos = p.protos.into_iter().map(|c| Fun::load(c, keep) as *const Fun).collect();
        let f = Box::into_raw(Box::new(Fun {
            code,
            starts,
            consts: p.consts.into_boxed_slice(),
            protos,
            upvals: p.upvals.into_boxed_slice(),
            params: usize::from(p.params),
            vararg: p.vararg,
            regs: usize::from(p.regs),
            lines: p.lines,
            name: p.name,
        }));
        keep(f);
        f
    }
    /// The source line of the instruction before `pc` (a saved resume point), 0 when unknown.
    pub fn line_before(&self, pc: *const u64) -> u32 {
        let at = (pc as usize).wrapping_sub(self.code.as_ptr() as usize) / size_of::<u64>();
        let n = self.starts.partition_point(|&s| (s as usize) < at);
        n.checked_sub(1).and_then(|i| self.lines.get(i)).copied().unwrap_or(0)
    }
    pub fn entry(&self) -> *const u64 {
        self.code.as_ptr()
    }
}
