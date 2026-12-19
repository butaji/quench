//! A loaded prototype: its threaded code (`code.rs`) with the constants and inline-cache sites in
//! the cells that use them. Loaded prototypes are permanent; their constants are roots of the
//! collector.

use super::code;
use crate::proto::{Proto, UpvalDesc, VarKind, VarNote};
use crate::value::Value;

pub struct Fun {
    pub code: Box<[u64]>,
    /// The word offset of each instruction's cell (and the code's end).
    starts: Box<[u32]>,
    pub consts: Box<[Value]>,
    pub protos: Box<[*const Fun]>,
    pub upvals: Box<[UpvalDesc]>,
    pub params: usize,
    /// The most arguments a call passes with the frame in place: its parameter count when it takes
    /// variable arguments (more move the frame, `lay_frame`), else any number.
    pub fixed: usize,
    pub regs: usize,
    pub lines: Vec<u32>,
    /// The operand descriptions, in pc order (`describe`).
    pub notes: Box<[VarNote]>,
    pub names: Box<str>,
    pub name: String,
    /// The chunk's display name: the prefix of messages from this code.
    pub source: String,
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
            fixed: if p.vararg { usize::from(p.params) } else { usize::MAX },
            regs: usize::from(p.regs),
            lines: p.lines,
            notes: p.notes.into_boxed_slice(),
            names: p.names.into_boxed_str(),
            name: p.name,
            source: p.source,
        }));
        keep(f);
        f
    }
    /// The source line of the instruction before `pc` (a saved resume point), 0 when unknown.
    pub fn line_before(&self, pc: *const u64) -> u32 {
        self.at_before(pc).and_then(|i| self.lines.get(i)).copied().unwrap_or(0)
    }
    /// The description of operand `slot` of the instruction before `pc`, if the compiler named it.
    pub fn describe(&self, pc: *const u64, slot: u8) -> Option<(VarKind, &str)> {
        let at = self.at_before(pc)? as u32;
        let i = self.notes.partition_point(|n| n.pc < at);
        self.notes[i..].iter().take_while(|n| n.pc == at).find(|n| n.slot == slot).map(|n| (n.kind, n.name(&self.names)))
    }
    /// The index of the instruction before `pc` (a saved resume point).
    fn at_before(&self, pc: *const u64) -> Option<usize> {
        let at = (pc as usize).wrapping_sub(self.code.as_ptr() as usize) / size_of::<u64>();
        self.starts.partition_point(|&s| (s as usize) < at).checked_sub(1)
    }
    pub fn vararg(&self) -> bool {
        self.fixed != usize::MAX
    }
    pub fn entry(&self) -> *const u64 {
        self.code.as_ptr()
    }
}
