use std::cell::RefCell;

const LAYOUT: &str = include_str!("../../qc/kernel/layout.qc");

pub const fn layout(name: &str) -> u64 { word_of(LAYOUT, name) }

/// The number right after "(NAME " in the QC source SRC.
pub const fn word_of(src: &str, name: &str) -> u64 {
    let (src, key) = (src.as_bytes(), name.as_bytes());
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
    panic!("a QC table does not bind a name the VM core reads")
}

pub const TAG_SHIFT: u32 = layout("TAG-SHIFT") as u32;
pub const TAG_MIN: u64 = layout("TAG-MIN");
pub const TAG_CONST: u64 = layout("TAG-CONST");
pub const TAG_PTR: u64 = layout("TAG-PTR");
pub const TAG_INT: u64 = layout("TAG-INT");
const PAYLOAD: u64 = (1 << TAG_SHIFT) - 1;
const HDR_SIZE_SHIFT: u32 = layout("HDR-SIZE-SHIFT") as u32;
pub const HDR_MARK_SHIFT: u32 = layout("HDR-MARK-SHIFT") as u32;
pub const HDR_SIZE_MASK: u64 = layout("HDR-SIZE-MASK");
pub const K_BLOCK: u64 = layout("K-BLOCK");
pub const K_PAIR: u64 = layout("K-PAIR");
pub const K_CLO: u64 = layout("K-CLO");
pub const K_INT64: u64 = layout("K-INT64");
pub const K_STR: u64 = layout("K-STR");
pub const K_KONT: u64 = layout("K-KONT");
pub const STR_LEN: usize = layout("STR-LEN") as usize;
pub const STR_HASH: usize = layout("STR-HASH") as usize;
pub const STR_BYTES: usize = layout("STR-BYTES") as usize;
pub const PAIR_CAR: usize = layout("PAIR-CAR") as usize;
pub const PAIR_CDR: usize = layout("PAIR-CDR") as usize;
pub const CLO_CODE: usize = layout("CLO-CODE") as usize;
pub const CLO_CAPS: usize = layout("CLO-CAPS") as usize;
pub const WORD: u64 = layout("WORD-BYTES");
const LINE_SHIFT: u32 = layout("LINE-SHIFT") as u32;
const BLOCK_BYTES: u64 = layout("BLOCK-BYTES");
const STATIC_RESERVE: u64 = layout("STATIC-RESERVE");
const REGS_RESERVE: u64 = layout("REGS-RESERVE");
/// The distance between the parts of a program's memory.
const APART: u64 = 1 << 39;
const S_CURSOR: usize = layout("S-CURSOR") as usize;
const S_LIMIT: usize = layout("S-LIMIT") as usize;
pub const S_REFILL: usize = layout("S-REFILL") as usize;
const S_HEAP_LO: usize = layout("S-HEAP-LO") as usize;
const S_HEAP_HI: usize = layout("S-HEAP-HI") as usize;
pub const S_REGS_LO: usize = layout("S-REGS-LO") as usize;
pub const S_REGS_TOP: usize = layout("S-REGS-TOP") as usize;
pub const S_EPOCH: usize = layout("S-EPOCH") as usize;
pub const S_SPENT: usize = layout("S-SPENT") as usize;
pub const S_GCS: usize = layout("S-GCS") as usize;
pub const S_IN_REFILL: usize = layout("S-IN-REFILL") as usize;
pub const S_QUIET: usize = layout("S-QUIET") as usize;
pub const S_OVERFLOW: usize = layout("S-OVERFLOW") as usize;
pub const S_SECOND: usize = layout("S-SECOND") as usize;
pub const S_ALLOCATED: usize = layout("S-ALLOCATED") as usize;
const S_STATICS: usize = layout("S-STATICS") as usize;
pub(super) const STATE_WORDS: usize = layout("STATE-WORDS") as usize;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct W(pub u64);

const fn boxed(tag: u64, payload: u64) -> W { W((tag << TAG_SHIFT) | (payload & PAYLOAD)) }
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
    #[inline(always)] pub const fn small(i: i64) -> Option<W> { if i >= INT_MIN && i <= INT_MAX { Some(boxed(TAG_INT, i as u64)) } else { None } }
    #[inline(always)] pub const fn uint(u: u64) -> W { boxed(TAG_INT, u) }
    #[inline(always)] pub const fn is_small(self) -> bool { self.tag() == TAG_INT }
    #[inline(always)] pub const fn small_of(self) -> i64 { ((self.0 << (64 - TAG_SHIFT)) as i64) >> (64 - TAG_SHIFT) }
    #[inline(always)] pub fn float(f: f64) -> W { W(if f.is_nan() { CANON_NAN | f.to_bits() & 1 << 63 } else { f.to_bits() }) }
    #[inline(always)] pub const fn is_float(self) -> bool { self.tag() < TAG_MIN }
    #[inline(always)] pub const fn as_float(self) -> f64 { f64::from_bits(self.0) }
    #[inline(always)] pub const fn ptr(addr: u64) -> W { boxed(TAG_PTR, addr) }
    #[inline(always)] pub const fn is_ptr(self) -> bool { self.tag() == TAG_PTR }
    #[inline(always)] pub const fn bool(b: bool) -> W { boxed(TAG_INT, b as u64) }
    #[inline(always)] pub const fn truthy(self) -> bool { self.0 != W::ZERO.0 && self.0 != W::FALSE.0 }
    #[inline(always)] fn at(self) -> *mut u64 { self.payload() as *mut u64 }
}

pub enum Fault { Refill(u64), Error(String) }

impl From<String> for Fault { fn from(s: String) -> Fault { Fault::Error(s) } }
impl From<&str> for Fault { fn from(s: &str) -> Fault { Fault::Error(s.into()) } }

pub struct Mem { state: *mut u64, statics: *mut u64, maps: [(*mut u8, usize); 5], strs: RefCell<std::collections::HashMap<Vec<u8>, W, super::Fixed>>, pairs: RefCell<std::collections::HashMap<(u64, u64), W, super::Fixed>>, pub kinds: [W; 7] }

fn map_at(addr: u64, bytes: u64) -> *mut u8 {
    #[cfg(target_os = "linux")]
    let fixed = if addr == 0 { 0 } else { libc::MAP_FIXED_NOREPLACE };
    #[cfg(not(target_os = "linux"))]
    let fixed = 0;
    let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | fixed;
    let p = unsafe { libc::mmap(addr as *mut _, bytes as usize, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0) };
    assert!(p != libc::MAP_FAILED && (addr == 0 || p as u64 == addr), "cannot reserve {bytes} bytes at {addr:#x}");
    p.cast()
}

pub fn room() -> u64 {
    let mut lim = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    unsafe { libc::getrlimit(libc::RLIMIT_AS, &mut lim) };
    lim.rlim_cur / 4
}

impl Drop for Mem {
    fn drop(&mut self) {
        for (p, n) in self.maps { unsafe { libc::munmap(p.cast(), n); } }
    }
}

impl Mem {
    pub fn new() -> Mem {
        Mem::at(0)
    }

    /// A program's memory at fixed addresses, so an image can hold what its definitions made. With 0 the system chooses them.
    pub fn at(statics: u64) -> Mem {
        let part = |k: u64| if statics == 0 { 0 } else { statics + k * APART };
        let (statics, regs) = (map_at(statics, STATIC_RESERVE), map_at(part(1), REGS_RESERVE));
        let bytes = const { layout("HEAP-RESERVE") }.min(1 << (63 - room().leading_zeros()));
        let (heap, lines, marks) = (map_at(part(2), bytes + BLOCK_BYTES), map_at(part(3), bytes >> LINE_SHIFT), map_at(part(4), bytes / 2));
        let lo = (heap as u64).next_multiple_of(BLOCK_BYTES);
        let maps = [(heap, (bytes + BLOCK_BYTES) as usize), (lines, (bytes >> LINE_SHIFT) as usize), (statics, STATIC_RESERVE as usize), (regs, REGS_RESERVE as usize), (marks, (bytes / 2) as usize)];
        let mut m = Mem { state: statics.cast(), statics: statics.cast(), maps, strs: Default::default(), pairs: Default::default(), kinds: [W::NIL; 7] };
        for s in 0..STATE_WORDS { m.set_st(s, W::ZERO) }
        for (s, v) in [(const { layout("S-CURSOR") }, lo), (const { layout("S-LIMIT") }, lo + BLOCK_BYTES), (const { layout("S-HEAP-LO") }, lo), (const { layout("S-FRONTIER") }, lo + BLOCK_BYTES), (const { layout("S-HEAP-HI") }, lo + bytes),
            (const { layout("S-LINES") }, lines as u64), (const { layout("S-REGS-LO") }, regs as u64 + 16), (const { layout("S-REGS-TOP") }, regs as u64 + 24), (const { layout("S-MARKS") }, marks as u64), (const { layout("S-EPOCH") }, 1),
            (const { layout("S-SCAN") }, lo + BLOCK_BYTES), (const { layout("S-BUDGET") }, const { layout("MIN-BUDGET") }), (const { layout("S-SPENT") }, BLOCK_BYTES), (const { layout("S-IN-REFILL") }, 0), (const { layout("S-STATICS") }, statics as u64 + STATE_WORDS as u64 * WORD)] {
            m.set_st(s as usize, W::uint(v));
        }
        unsafe { *(regs as *mut u64) = W::uint(0).0; *(regs as *mut u64).add(1) = W::uint(0).0 }
        // Two constants compiled code compares with, where it can name them in one byte.
        m.set_st(const { layout("S-NIL-WORD") } as usize, W::NIL);
        m.set_st(const { layout("S-INT-WORD") } as usize, W::uint(0));
        m.set_st(S_REFILL, W::NIL);
        m.set_st(S_OVERFLOW, W::NIL);
        unsafe { *(regs as *mut W).add(2) = W::NIL };
        m.kinds = ["int", "float", "ptr", "fn", "sym", "nil", "list"].map(|k| m.static_str(k.as_bytes()));
        m
    }

    pub fn region_offset(&self, a: u64) -> u64 {
        let (lo, hi) = (self.st(S_HEAP_LO).payload(), self.st(S_HEAP_HI).payload());
        let sl = self.statics as u64;
        if (lo..hi).contains(&a) { a - lo } else if (sl..sl + STATIC_RESERVE).contains(&a) { (a - sl) | (1 << 46) } else { a }
    }

    pub fn static_pair(&self, a: W, d: W) -> W {
        *self.pairs.borrow_mut().entry((a.0, d.0)).or_insert_with(|| { let w = self.alloc_static(K_PAIR, 2); set(w, PAIR_CAR, a); set(w, PAIR_CDR, d); w })
    }
    pub fn static_str(&self, bytes: &[u8]) -> W {
        *self.strs.borrow_mut().entry(bytes.to_vec()).or_insert_with(|| { let w = self.alloc_static(K_STR, str_words(bytes.len())); fill_str(w, bytes, &[]); w })
    }
    /// The programs printed from now on use the text `w` itself wherever they hold a text with its bytes.
    pub fn keep_str(&self, bytes: &[u8], w: W) { self.strs.borrow_mut().insert(bytes.to_vec(), w); }

    pub fn alloc_str(&self, bytes: &[u8]) -> Result<W, Fault> { self.alloc_cat(bytes, &[]) }
    pub fn alloc_cat(&self, a: &[u8], b: &[u8]) -> Result<W, Fault> { let w = self.alloc(K_STR, str_words(a.len() + b.len()))?; fill_str(w, a, b); Ok(w) }

    #[inline(always)] pub fn st(&self, i: usize) -> W { W(unsafe { *self.state.add(i) }) }
    #[inline(always)] pub fn set_st(&self, i: usize, w: W) { unsafe { *self.state.add(i) = w.0 } }
    pub fn state_addr(&self) -> u64 { self.state as u64 }
    pub fn regs(&self) -> *mut W { self.st(S_REGS_LO).payload() as *mut W }

    #[inline(always)]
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
        unsafe { *(cur as *mut u64) = header(kind, size).0 }
        Ok(W::ptr(cur))
    }

    pub fn static_next(&self) -> u64 { self.st(S_STATICS).payload() }

    pub fn static_from(&self, at: u64) { self.set_st(S_STATICS, W::uint(at)) }

    /// The memory a program has made: its state and statics, its heap up to the frontier and the marks of that heap's lines.
    pub fn made(&self) -> [(u64, usize); 3] {
        let at = |s: usize| self.st(s).payload();
        let (lo, end) = (at(S_HEAP_LO), at(const { layout("S-FRONTIER") } as usize));
        [(self.statics as u64, (self.static_next() - self.statics as u64) as usize), (lo, (end - lo) as usize), (at(const { layout("S-LINES") } as usize), ((end - lo) >> LINE_SHIFT) as usize)]
    }

    /// Maps what `made` gave, as FILE holds it from `at` on, each part on a page of its own. The heap keeps this process's end.
    pub fn map_made(&self, file: &std::fs::File, mut at: u64, lens: [usize; 3]) -> Result<(), String> {
        let end = self.st(S_HEAP_HI);
        for ((to, _), len) in self.made().into_iter().zip(lens) {
            crate::qs::code::map_file(to as usize, file, at, len, true).map_err(|e| e.to_string())?;
            at += len.next_multiple_of(crate::qs::code::PAGE) as u64;
        }
        self.set_st(S_HEAP_HI, end);
        Ok(())
    }

    pub fn alloc_static(&self, kind: u64, size: usize) -> W {
        let at = self.static_next();
        self.static_from(at + (size as u64 + 1) * WORD);
        assert!(self.static_next() - (self.statics as u64) < STATIC_RESERVE, "the literals overflow the static region");
        unsafe { *(at as *mut u64) = header(kind, size).0 }
        W::ptr(at)
    }

    #[inline(always)] pub fn is(&self, w: W, kind: u64) -> bool { w.is_ptr() && kind_of(w) == kind }

    #[inline(always)]
    pub fn int(&self, w: W) -> Option<i64> {
        if w.is_small() { Some(w.small_of()) } else if self.is(w, K_INT64) { Some(get(w, 1).0 as i64) } else { None }
    }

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
#[inline(always)] pub fn kind_of(w: W) -> u64 { get(w, 0).payload() & 0xFF }
#[inline(always)] pub fn size_of(w: W) -> usize { ((get(w, 0).payload() >> HDR_SIZE_SHIFT) & HDR_SIZE_MASK) as usize }
#[inline(always)] pub fn get(w: W, i: usize) -> W { W(unsafe { *w.at().add(i) }) }
#[inline(always)] pub fn set(w: W, i: usize, v: W) { unsafe { *w.at().add(i) = v.0 } }
#[inline(always)] pub fn slot_ptr(w: W, i: usize) -> *mut W { unsafe { w.at().add(i).cast() } }

pub const fn str_words(n: usize) -> usize { STR_BYTES - 1 + n.div_ceil(8) }

fn fill_str(w: W, a: &[u8], b: &[u8]) {
    set(w, STR_LEN, W::uint((a.len() + b.len()) as u64));
    set(w, STR_HASH, W::ZERO);
    let at = slot_ptr(w, STR_BYTES).cast::<u8>();
    unsafe { std::ptr::copy_nonoverlapping(a.as_ptr(), at, a.len()); std::ptr::copy_nonoverlapping(b.as_ptr(), at.add(a.len()), b.len()) }
}

pub fn str_bytes<'a>(w: W) -> &'a [u8] {
    unsafe { std::slice::from_raw_parts(slot_ptr(w, STR_BYTES).cast::<u8>(), get(w, STR_LEN).payload() as usize) }
}
