//! The VM core's memory: value words, the reserved regions, the bump, and the reads and writes of
//! object words. Every tag, offset and size is a constant of `qc/kernel/layout.qc`, read here by a const
//! parser, so the QC collector (`qc/kernel/heap.qc`) and this file share one declaration. Policy (where
//! the next hole is, when to collect, what is live) is QC's; this file only maps memory and bumps.

const LAYOUT: &str = include_str!("../../qc/kernel/layout.qc");

/// The int bound to `name` in layout.qc (a line `(NAME INT)`); a missing name fails the build.
const fn layout(name: &str) -> u64 {
    let (src, key) = (LAYOUT.as_bytes(), name.as_bytes());
    let mut i = 0;
    'scan: while i + key.len() + 2 < src.len() {
        if src[i] == b'(' && src[i + key.len() + 1] == b' ' {
            let mut j = 0;
            while j < key.len() {
                if src[i + 1 + j] != key[j] { i += 1; continue 'scan }
                j += 1;
            }
            let (mut k, mut v) = (i + key.len() + 2, 0u64);
            while src[k].is_ascii_digit() { v = v * 10 + (src[k] - b'0') as u64; k += 1 }
            return v;
        }
        i += 1;
    }
    panic!("layout.qc does not bind a name the VM core reads")
}

pub const TAG_SHIFT: u32 = layout("TAG-SHIFT") as u32;
pub const TAG_MIN: u64 = layout("TAG-MIN");
pub const TAG_CONST: u64 = layout("TAG-CONST");
pub const TAG_PTR: u64 = layout("TAG-PTR");
pub const TAG_INT: u64 = layout("TAG-INT");
const PAYLOAD: u64 = (1 << TAG_SHIFT) - 1;
const HDR_SIZE_SHIFT: u32 = layout("HDR-SIZE-SHIFT") as u32;
pub const HDR_SIZE_MASK: u64 = layout("HDR-SIZE-MASK");
pub const K_BLOCK: u64 = layout("K-BLOCK");
pub const K_PAIR: u64 = layout("K-PAIR");
pub const K_CLO: u64 = layout("K-CLO");
pub const K_KONT: u64 = layout("K-KONT");
pub const K_INT64: u64 = layout("K-INT64");
pub const K_STR: u64 = layout("K-STR");
pub const STR_LEN: usize = layout("STR-LEN") as usize;
pub const STR_HASH: usize = layout("STR-HASH") as usize;
pub const STR_BYTES: usize = layout("STR-BYTES") as usize;
pub const PAIR_CAR: usize = layout("PAIR-CAR") as usize;
pub const PAIR_CDR: usize = layout("PAIR-CDR") as usize;
pub const CLO_CODE: usize = layout("CLO-CODE") as usize;
pub const CLO_CAPS: usize = layout("CLO-CAPS") as usize;
pub const KONT_NREGS: usize = layout("KONT-NREGS") as usize;
pub const KONT_NFRAMES: usize = layout("KONT-NFRAMES") as usize;
pub const KONT_LIVE: usize = layout("KONT-LIVE") as usize;
pub const KONT_REGS: usize = layout("KONT-REGS") as usize;
pub const FRAME_WORDS: usize = layout("FRAME-WORDS") as usize;
pub const FRAME_BASE_SHIFT: u32 = layout("FRAME-BASE-SHIFT") as u32;
pub const FRAME_RET_SHIFT: u32 = layout("FRAME-RET-SHIFT") as u32;
pub const FRAME_RET_MASK: u64 = layout("FRAME-RET-MASK");
pub const WORD: u64 = layout("WORD-BYTES");
const LINE_SHIFT: u32 = layout("LINE-SHIFT") as u32;
const BLOCK_BYTES: u64 = layout("BLOCK-BYTES");
const HEAP_RESERVE: u64 = layout("HEAP-RESERVE");
const STATIC_RESERVE: u64 = layout("STATIC-RESERVE");
const REGS_RESERVE: u64 = layout("REGS-RESERVE");
const FRAMES_RESERVE: u64 = layout("FRAMES-RESERVE");
/// The registers and frames a call may take: the reserves less the slack a refill call needs.
pub const STACK_SLACK: usize = layout("STACK-SLACK") as usize;
pub const REGS_MAX: usize = (REGS_RESERVE / WORD) as usize - STACK_SLACK;
pub const FRAMES_MAX: usize = (FRAMES_RESERVE / WORD) as usize / FRAME_WORDS - STACK_SLACK;
const MARKS_RESERVE: u64 = layout("MARKS-RESERVE");
const MIN_BUDGET: u64 = layout("MIN-BUDGET");
const S_CURSOR: usize = layout("S-CURSOR") as usize;
const S_LIMIT: usize = layout("S-LIMIT") as usize;
pub const S_REFILL: usize = layout("S-REFILL") as usize;
const S_HEAP_LO: usize = layout("S-HEAP-LO") as usize;
const S_FRONTIER: usize = layout("S-FRONTIER") as usize;
const S_HEAP_HI: usize = layout("S-HEAP-HI") as usize;
const S_LINES: usize = layout("S-LINES") as usize;
const S_REGS_LO: usize = layout("S-REGS-LO") as usize;
pub const S_REGS_TOP: usize = layout("S-REGS-TOP") as usize;
const S_FRAMES_LO: usize = layout("S-FRAMES-LO") as usize;
pub const S_FRAMES_TOP: usize = layout("S-FRAMES-TOP") as usize;
const S_MARKS: usize = layout("S-MARKS") as usize;
const S_EPOCH: usize = layout("S-EPOCH") as usize;
const S_SCAN: usize = layout("S-SCAN") as usize;
const S_BUDGET: usize = layout("S-BUDGET") as usize;
const S_SPENT: usize = layout("S-SPENT") as usize;
pub const S_IN_REFILL: usize = layout("S-IN-REFILL") as usize;
pub const S_OVERFLOW: usize = layout("S-OVERFLOW") as usize;
pub const S_ALLOCATED: usize = layout("S-ALLOCATED") as usize;
const STATE_WORDS: usize = layout("STATE-WORDS") as usize;

/// A value word (layout.qc).
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct W(pub u64);

const fn boxed(tag: u64, payload: u64) -> W { W((tag << TAG_SHIFT) | (payload & PAYLOAD)) }
/// The quiet NaN every NaN becomes, keeping only its sign (0xFFF8, the negative one, is below TAG-MIN).
const CANON_NAN: u64 = 0x7FF8_0000_0000_0000;
const INT_MIN: i64 = -(1 << (TAG_SHIFT - 1));
const INT_MAX: i64 = (1 << (TAG_SHIFT - 1)) - 1;

impl W {
    pub const NIL: W = boxed(TAG_CONST, layout("C-NIL"));
    pub const FALSE: W = boxed(TAG_CONST, layout("C-FALSE"));
    pub const TRUE: W = boxed(TAG_CONST, layout("C-TRUE"));
    pub const ZERO: W = boxed(TAG_INT, 0);

    #[inline(always)] pub const fn tag(self) -> u64 { self.0 >> TAG_SHIFT }
    #[inline(always)] pub const fn payload(self) -> u64 { self.0 & PAYLOAD }
    /// The int word of `i`, when `i` fits the payload.
    #[inline(always)] pub const fn small(i: i64) -> Option<W> { if i >= INT_MIN && i <= INT_MAX { Some(boxed(TAG_INT, i as u64)) } else { None } }
    /// The int word of a value known to fit (a count, an address, a code index).
    #[inline(always)] pub const fn uint(u: u64) -> W { boxed(TAG_INT, u) }
    #[inline(always)] pub const fn is_small(self) -> bool { self.tag() == TAG_INT }
    #[inline(always)] pub const fn small_of(self) -> i64 { ((self.0 << (64 - TAG_SHIFT)) as i64) >> (64 - TAG_SHIFT) }
    #[inline(always)] pub fn float(f: f64) -> W { W(if f.is_nan() { CANON_NAN | f.to_bits() & 1 << 63 } else { f.to_bits() }) }
    #[inline(always)] pub const fn is_float(self) -> bool { self.tag() < TAG_MIN }
    #[inline(always)] pub const fn as_float(self) -> f64 { f64::from_bits(self.0) }
    #[inline(always)] pub const fn ptr(addr: u64) -> W { boxed(TAG_PTR, addr) }
    #[inline(always)] pub const fn is_ptr(self) -> bool { self.tag() == TAG_PTR }
    #[inline(always)] pub const fn bool(b: bool) -> W { W::small_bit(b) }
    #[inline(always)] const fn small_bit(b: bool) -> W { boxed(TAG_INT, b as u64) }
    /// Only the int 0 and `#f` are false.
    #[inline(always)] pub const fn truthy(self) -> bool { self.0 != W::ZERO.0 && self.0 != W::FALSE.0 }
    #[inline(always)] fn at(self) -> *mut u64 { self.payload() as *mut u64 }
}

/// Why an instruction stopped: the heap must be refilled with this many bytes before it is retried,
/// or a fault with its message.
pub enum Fault { Refill(u64), Error(String) }

impl From<String> for Fault { fn from(s: String) -> Fault { Fault::Error(s) } }
impl From<&str> for Fault { fn from(s: &str) -> Fault { Fault::Error(s.into()) } }

/// The mapped regions of a run. The state block is the first words of the static region; the static
/// region also holds the program's literals, which are never collected (they point only to literals).
pub struct Mem { state: *mut u64, statics: *mut u64, static_top: usize, maps: [(*mut u8, usize); 6], strs: std::collections::HashMap<Vec<u8>, W, super::Fixed>, pub kinds: [W; 7] }

fn map(bytes: u64) -> *mut u8 {
    map_at(0, bytes)
}

/// A reserve of `bytes` at `addr` (anywhere when 0): machine code built for a fixed address finds its
/// state block and literals there.
fn map_at(addr: u64, bytes: u64) -> *mut u8 {
    #[cfg(target_os = "linux")]
    let fixed = if addr == 0 { 0 } else { libc::MAP_FIXED_NOREPLACE };
    #[cfg(not(target_os = "linux"))]
    let fixed = 0;
    let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | fixed;
    // SAFETY: an anonymous private mapping with no backing until touched; a failure is checked.
    let p = unsafe { libc::mmap(addr as *mut _, bytes as usize, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0) };
    assert!(p != libc::MAP_FAILED && (addr == 0 || p as u64 == addr), "cannot reserve {bytes} bytes at {addr:#x}");
    p.cast()
}

impl Drop for Mem {
    fn drop(&mut self) {
        // SAFETY: each region was mapped by `map` with this length and is not used after the run.
        for (p, n) in self.maps { unsafe { libc::munmap(p.cast(), n); } }
    }
}

impl Mem {
    pub fn new() -> Mem {
        Mem::at(0)
    }

    /// A memory whose state block and literals start at `statics` (anywhere when 0).
    pub fn at(statics: u64) -> Mem {
        let block = || -> u64 { BLOCK_BYTES };
        let heap = map(HEAP_RESERVE + BLOCK_BYTES);
        let lo = (heap as u64).next_multiple_of(block());
        let lines = map(HEAP_RESERVE >> LINE_SHIFT);
        let (statics, regs, frames, marks) = (map_at(statics, STATIC_RESERVE), map(REGS_RESERVE), map(FRAMES_RESERVE), map(MARKS_RESERVE));
        let maps = [(heap, (HEAP_RESERVE + BLOCK_BYTES) as usize), (lines, (HEAP_RESERVE >> LINE_SHIFT) as usize), (statics, STATIC_RESERVE as usize), (regs, REGS_RESERVE as usize), (frames, FRAMES_RESERVE as usize), (marks, MARKS_RESERVE as usize)];
        let mut m = Mem { state: statics.cast(), statics: statics.cast(), static_top: STATE_WORDS, maps, strs: Default::default(), kinds: [W::NIL; 7] };
        for s in 0..STATE_WORDS { m.set_st(s, W::ZERO) }
        for (s, v) in [(S_CURSOR, lo), (S_LIMIT, lo + BLOCK_BYTES), (S_HEAP_LO, lo), (S_FRONTIER, lo + BLOCK_BYTES), (S_HEAP_HI, lo + HEAP_RESERVE),
            (S_LINES, lines as u64), (S_REGS_LO, regs as u64), (S_REGS_TOP, regs as u64), (S_FRAMES_LO, frames as u64), (S_FRAMES_TOP, frames as u64),
            (S_MARKS, marks as u64), (S_EPOCH, 1), (S_SCAN, lo + BLOCK_BYTES), (S_BUDGET, MIN_BUDGET), (S_SPENT, BLOCK_BYTES), (S_IN_REFILL, 0)] {
            m.set_st(s, W::uint(v));
        }
        m.set_st(S_REFILL, W::NIL);
        m.set_st(S_OVERFLOW, W::NIL);
        m.kinds = ["int", "float", "ptr", "fn", "sym", "nil", "list"].map(|k| m.static_str(k.as_bytes()));
        m
    }

    /// The offset of pointer payload `a` in its region (heap or static; else the address): the same in every
    /// run of a program, so a hash of it, and the cost of a table keyed by it, is too.
    pub fn region_offset(&self, a: u64) -> u64 {
        let (lo, hi) = (self.st(S_HEAP_LO).payload(), self.st(S_HEAP_HI).payload());
        let sl = self.statics as u64;
        if (lo..hi).contains(&a) { a - lo } else if (sl..sl + STATIC_RESERVE).contains(&a) { (a - sl) | (1 << 46) } else { a }
    }

    /// The literal string of `bytes`, one object per text in the static region.
    pub fn static_str(&mut self, bytes: &[u8]) -> W {
        if let Some(&w) = self.strs.get(bytes) { return w }
        let w = self.alloc_static(K_STR, str_words(bytes.len()));
        fill_str(w, bytes);
        self.strs.insert(bytes.to_vec(), w);
        w
    }

    /// A new string of `bytes` in the heap.
    pub fn alloc_str(&self, bytes: &[u8]) -> Result<W, Fault> {
        let w = self.alloc(K_STR, str_words(bytes.len()))?;
        fill_str(w, bytes);
        Ok(w)
    }

    #[inline(always)] pub fn st(&self, i: usize) -> W { W(unsafe { *self.state.add(i) }) }
    #[inline(always)] pub fn set_st(&self, i: usize, w: W) { unsafe { *self.state.add(i) = w.0 } }
    /// The state block's address (`%state`).
    pub fn state_addr(&self) -> u64 { self.state as u64 }
    pub fn regs(&self) -> *mut W { self.st(S_REGS_LO).payload() as *mut W }
    pub fn frames(&self) -> *mut W { self.st(S_FRAMES_LO).payload() as *mut W }

    /// A new object of `size` words of kind `kind`, its words unset (the caller fills them), or the
    /// refill the heap needs first.
    #[inline(always)]
    /// Room for `bytes` more in the current hole, or the refill that makes it (allocates nothing).
    pub fn reserve(&self, bytes: u64) -> Result<(), Fault> {
        let (cur, lim) = (self.st(S_CURSOR).payload(), self.st(S_LIMIT).payload());
        if cur + bytes > lim { self.alloc(K_PAIR, (bytes / WORD) as usize).map(|_| ()) } else { Ok(()) }
    }

    pub fn alloc(&self, kind: u64, size: usize) -> Result<W, Fault> {
        if size as u64 > HDR_SIZE_MASK { return Err(Fault::Error(format!("an object of {size} words is past the largest size"))) }
        let bytes = (size as u64 + 1) * WORD;
        let (cur, lim) = (self.st(S_CURSOR).payload(), self.st(S_LIMIT).payload());
        if cur + bytes > lim {
            return Err(match self.st(S_IN_REFILL).payload() {
                0 if !self.st(S_REFILL).is_ptr() => Fault::Error("the heap is spent before the collector is installed".into()),
                0 => Fault::Refill(bytes),
                1 => Fault::Error("the collector allocated".into()),
                _ => Fault::Error("the heap reserve is spent".into()),
            });
        }
        self.set_st(S_CURSOR, W::uint(cur + bytes));
        self.set_st(S_ALLOCATED, W::uint(self.st(S_ALLOCATED).payload() + size as u64 + 1));
        // SAFETY: [cur, cur + bytes) is inside the hole the refill handed out.
        unsafe { *(cur as *mut u64) = header(kind, size).0 }
        Ok(W::ptr(cur))
    }

    /// The address the next static object gets.
    pub fn static_next(&self) -> u64 { self.statics as u64 + (self.static_top as u64) * WORD }

    /// The literals past the state block, as bytes (`load_statics` puts them back).
    pub fn statics_bytes(&self) -> Vec<u8> {
        // SAFETY: the words from STATE_WORDS to static_top are the region's literals.
        unsafe { std::slice::from_raw_parts(self.statics.add(STATE_WORDS).cast::<u8>(), (self.static_top - STATE_WORDS) * WORD as usize) }.to_vec()
    }

    /// Puts back literals `statics_bytes` gave, for a memory at the same address.
    pub fn load_statics(&mut self, bytes: &[u8]) {
        let words = bytes.len() / WORD as usize;
        assert!(((STATE_WORDS + words) as u64 * WORD) < STATIC_RESERVE, "the literals overflow the static region");
        // SAFETY: inside the static region, below its reserve.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.statics.add(STATE_WORDS).cast::<u8>(), bytes.len()) };
        self.static_top = STATE_WORDS + words;
    }

    /// A literal object: in the static region, never collected.
    pub fn alloc_static(&mut self, kind: u64, size: usize) -> W {
        let at = self.static_top;
        self.static_top += size + 1;
        assert!(((self.static_top as u64) * WORD) < STATIC_RESERVE, "the literals overflow the static region");
        // SAFETY: inside the static region, below its reserve.
        let p = unsafe { self.statics.add(at) };
        unsafe { *p = header(kind, size).0 }
        W::ptr(p as u64)
    }

    /// Whether `w` points at an object of kind `kind`.
    #[inline(always)] pub fn is(&self, w: W, kind: u64) -> bool { w.is_ptr() && kind_of(w) == kind }

    /// The int `w` holds: inline, or in an INT64 box.
    #[inline(always)]
    pub fn int(&self, w: W) -> Option<i64> {
        if w.is_small() { Some(w.small_of()) } else if self.is(w, K_INT64) { Some(get(w, 1).0 as i64) } else { None }
    }

    /// The word of the int `i`: inline when it fits, else a new INT64 box.
    #[inline(always)]
    pub fn mk_int(&self, i: i64) -> Result<W, Fault> {
        if let Some(w) = W::small(i) { return Ok(w) }
        let b = self.alloc(K_INT64, 1)?;
        set(b, 1, W(i as u64));
        Ok(b)
    }
}

impl Default for Mem { fn default() -> Mem { Mem::new() } }

#[inline(always)] pub const fn header(kind: u64, size: usize) -> W { W::uint(kind | ((size as u64) << HDR_SIZE_SHIFT)) }
/// The kind and size of the object `w` points at.
#[inline(always)] pub fn kind_of(w: W) -> u64 { get(w, 0).payload() & 0xFF }
#[inline(always)] pub fn size_of(w: W) -> usize { ((get(w, 0).payload() >> HDR_SIZE_SHIFT) & HDR_SIZE_MASK) as usize }
/// Word `i` of the object `w` points at (0 is its header).
#[inline(always)] pub fn get(w: W, i: usize) -> W { W(unsafe { *w.at().add(i) }) }
#[inline(always)] pub fn set(w: W, i: usize, v: W) { unsafe { *w.at().add(i) = v.0 } }
/// The address of word `i` of the object `w`.
#[inline(always)] pub fn slot_ptr(w: W, i: usize) -> *mut W { unsafe { w.at().add(i).cast() } }

/// The words of a string object of `n` bytes: its count, its hash, then the bytes.
pub const fn str_words(n: usize) -> usize { STR_BYTES - 1 + n.div_ceil(8) }

fn fill_str(w: W, bytes: &[u8]) {
    set(w, STR_LEN, W::uint(bytes.len() as u64));
    set(w, STR_HASH, W::ZERO);
    // SAFETY: the object has `str_words(bytes.len())` words, the bytes fit after STR_BYTES.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), slot_ptr(w, STR_BYTES).cast::<u8>(), bytes.len()) }
}

/// The bytes of the string `w` points at.
pub fn str_bytes<'a>(w: W) -> &'a [u8] {
    // SAFETY: a STR object holds its byte count then that many bytes; objects do not move.
    unsafe { std::slice::from_raw_parts(slot_ptr(w, STR_BYTES).cast::<u8>(), get(w, STR_LEN).payload() as usize) }
}
