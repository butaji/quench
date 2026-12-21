//! A loaded prototype: its threaded code (`code.rs`) with the constants and inline-cache sites in
//! the cells that use them. The heap owns every `Fun` (`Heap::load_fun`) and frees it once nothing
//! reaches it: a closure (`Func`) of it, or the prototype of a live parent (`protos`). A running
//! frame's closure sits in the stack below its base, so running code is reached too. The constants
//! are traced with their `Fun` (`Marker::fun`). Inline-cache sites hold no roots: the values they
//! cache are reachable through the tables they watch, and a change to one invalidates the site
//! (`depend.rs`).

use super::code;
use super::run::{Handler, Status, dispatch};
use super::Vm;
use crate::op::Ins;
use crate::proto::{Proto, UpvalDesc, VarKind, VarNote};
use crate::value::Value;

pub struct Fun {
    /// Where a call starts: `stub` until the first call translates the code, then `code`.
    pub(crate) entry: *const u64,
    /// The cell a call runs before the first: the translating handler, then this `Fun`. It stays,
    /// so a frame laid before the translation still finds the code.
    stub: [u64; code::HEAD],
    /// The instructions, as loaded: the source a copy of this prototype translates again
    /// (`duplicate`). An image drops them once it is translated (`prepare_image`).
    pub(crate) ins: Box<[Ins]>,
    pub code: Box<[u64]>,
    /// The word offset of each instruction's cell (and the code's end).
    starts: Box<[u32]>,
    pub consts: Box<[Value]>,
    pub protos: Box<[*const Fun]>,
    /// Set by the collector while it traces the heap (`Marker::fun`), cleared by the sweep.
    pub marked: bool,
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
    /// Loads `p` and its nested prototypes; each made `Fun` is also pushed to `funs`, which owns them.
    pub fn load(p: Box<Proto>, funs: &mut Vec<*mut Fun>) -> *mut Fun {
        let p = *p;
        let protos = p.protos.into_iter().map(|c| Fun::load(c, funs) as *const Fun).collect();
        let f = Box::into_raw(Box::new(Fun {
            entry: std::ptr::null(),
            stub: [stub_handler() as u64, 0],
            ins: p.code.into_boxed_slice(),
            code: Box::default(),
            starts: Box::default(),
            consts: p.consts.into_boxed_slice(),
            protos,
            marked: false,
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
        // SAFETY: just made; the stub names its Fun, whose box does not move.
        unsafe {
            (*f).stub[code::HEAD - 1] = f as u64;
            (*f).entry = (*f).stub.as_ptr();
        }
        funs.push(f);
        f
    }
    /// A new prototype with this one's code, flags and names, and constants `consts` (the caller's
    /// renaming of this one's): untranslated, with no nested prototypes yet, which the caller sets
    /// (`protos`). Its code is translated at its first call, as a loaded one's is.
    pub(crate) fn duplicate(&self, consts: Box<[Value]>) -> *mut Fun {
        let f = Box::into_raw(Box::new(Fun {
            entry: std::ptr::null(),
            stub: [stub_handler() as u64, 0],
            ins: self.ins.clone(),
            code: Box::default(),
            starts: Box::default(),
            consts,
            protos: Box::default(),
            marked: false,
            upvals: self.upvals.clone(),
            params: self.params,
            fixed: self.fixed,
            regs: self.regs,
            lines: self.lines.clone(),
            notes: self.notes.clone(),
            names: self.names.clone(),
            name: self.name.clone(),
            source: self.source.clone(),
        }));
        // SAFETY: just made; the stub names its Fun, whose box does not move.
        unsafe {
            (*f).stub[code::HEAD - 1] = f as u64;
            (*f).entry = (*f).stub.as_ptr();
        }
        f
    }
    /// The address range of the translated code (empty until the first call).
    pub(crate) fn code_range(&self) -> (usize, usize) {
        let start = self.code.as_ptr() as usize;
        (start, start + self.code.len() * size_of::<u64>())
    }
    /// Translates the instructions into threaded code (`code::translate`), once.
    fn translate(&mut self) {
        if self.code.is_empty() {
            (self.code, self.starts) = code::translate(&self.ins, &self.consts, &self.name);
            #[cfg(feature = "clif")]
            super::clif::mark_function(&mut self.code, &self.starts);
            self.entry = self.code.as_ptr();
        }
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
    /// The index of the instruction before `pc` (a saved resume point). An image drops `starts`
    /// after translating; the few calls that ask (error messages) walk the cells instead.
    fn at_before(&self, pc: *const u64) -> Option<usize> {
        let at = (pc as usize).wrapping_sub(self.code.as_ptr() as usize) / size_of::<u64>();
        if !self.starts.is_empty() {
            return self.starts.partition_point(|&s| (s as usize) < at).checked_sub(1);
        }
        let (mut word, mut n, mut last) = (0usize, 0usize, None);
        while word < self.code.len() && word < at {
            last = Some(n);
            // SAFETY: `word` is inside the translated code, so it starts a cell.
            let op = crate::op::Op::from_u8(unsafe { code::I(self.code.as_ptr().add(word)) }.ins().code())?;
            word += code::words(op);
            n += 1;
        }
        last
    }
    pub fn vararg(&self) -> bool {
        self.fixed != usize::MAX
    }
    #[inline(always)]
    pub fn entry(&self) -> *const u64 {
        self.entry
    }
}

impl Drop for Fun {
    fn drop(&mut self) {
        // The tier-up record of this code goes with it: its stubs are never reached again.
        #[cfg(feature = "clif")]
        super::clif::forget(&self.code);
    }
}

/// The handler of a function's stub: translates the function at its first call and runs it, so a
/// function that never runs is never translated.
extern "rust-preserve-none" fn h_translate(vm: &mut Vm, pc: *const u64, base: *mut Value) -> Status {
    // SAFETY: `pc` is a stub cell, run by the call being made.
    let entry = unsafe { translated(vm, pc) };
    dispatch!(vm, entry, base)
}

/// The stub's handler word: `h_translate`, in the convention every handler shares.
fn stub_handler() -> usize {
    h_translate as Handler as usize
}

/// Translates the function of the stub cell `pc` and makes the running frame start at its code:
/// the code's entry.
///
/// # Safety
/// `pc` is a stub cell (its last word its live Fun) and the running frame the call being made.
pub(crate) unsafe fn translated(vm: &mut Vm, pc: *const u64) -> *const u64 {
    // SAFETY: as the caller promises.
    unsafe {
        let fun = &mut *(*pc.add(code::HEAD - 1) as *mut Fun);
        fun.translate();
        (*vm.ci).pc = fun.entry;
        fun.entry
    }
}

impl Vm {
    /// An image cannot keep a first-call stub pointing into QX's address space.
    /// Translate every loaded function onto the fixed-address image handlers.
    pub(crate) fn prepare_image(&mut self) {
        for &ptr in &self.heap.funs {
            // SAFETY: the heap owns each live function and startup has no active frames.
            let fun = unsafe { &mut *ptr };
            fun.translate();
            fun.ins = Box::default();
            fun.starts = Box::default();
            fun.stub.fill(0);
        }
    }
}
