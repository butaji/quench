use std::cell::RefCell;

pub(super) const LAYOUT: &str = include_str!("../../qc/kernel/layout.qc");

pub const fn layout(name: &str) -> u64 { word_of(LAYOUT, name) }

/// The number N of the first "(NAME N" in the QC source SRC.
pub const fn word_of(src: &str, name: &str) -> u64 { words_of(src, [name])[0] }

/// The number N of the first "(NAME N" of each name, in one walk of SRC (one name: word_of).
pub const fn words_of<const N: usize>(src: &str, names: [&str; N]) -> [u64; N] {
    let src = src.as_bytes();
    let (mut out, mut seen, mut i) = ([0u64; N], [false; N], 0);
    while i < src.len() {
        if src[i] == b'(' {
            let mut e = i + 1;
            while e < src.len() && src[e] != b' ' && src[e] != b'(' && src[e] != b')' && src[e] != b'\n' { e += 1 }
            if e + 1 < src.len() && src[e] == b' ' && src[e + 1].is_ascii_digit() {
                let mut n = 0;
                while n < N {
                    let key = names[n].as_bytes();
                    if !seen[n] && key.len() == e - i - 1 {
                        let mut j = 0;
                        while j < key.len() && src[i + 1 + j] == if key[j] == b'_' { b'-' } else { key[j] } { j += 1 }
                        if j == key.len() {
                            let (mut k, mut v) = (e + 1, 0u64);
                            while k < src.len() && src[k].is_ascii_digit() { v = v * 10 + (src[k] - b'0') as u64; k += 1 }
                            out[n] = v; seen[n] = true;
                        }
                    }
                    n += 1;
                }
            }
        }
        i += 1;
    }
    let mut n = 0;
    while n < N { if !seen[n] { panic!("a QC table does not bind a name the VM core reads") } n += 1 }
    out
}

/// Each name is a row of layout.qc, spelled with _ for -.
macro_rules! layouts { ($($vis:vis $ty:ty: $($name:ident)*;)*) => { $($($vis const $name: $ty = layout(stringify!($name)) as $ty;)*)* } }
layouts! {
    pub u32: TAG_SHIFT HDR_MARK_SHIFT;
    pub u64: TAG_MIN TAG_CONST TAG_INT HDR_SIZE_MASK K_BLOCK K_PAIR K_CLO K_INT64 K_STR K_KONT;
    pub u32: HDR_SIZE_SHIFT LINE_SHIFT;
    pub usize: STR_LEN STR_HASH STR_BYTES PAIR_CAR PAIR_CDR CLO_CODE CLO_CAPS S_REFILL S_REGS_LO S_REGS_TOP S_EPOCH S_SPENT S_GCS S_IN_REFILL S_START S_CURSOR
        S_BUDGET S_CODE S_MINORS S_OVERFLOW S_ALLOCATED S_MOVED;
    u64: FLOAT_TAG BLOCK_BYTES STATIC_RESERVE REGS_RESERVE HEAP_RESERVE MIN_BUDGET;
    usize: S_LIMIT S_HEAP_LO S_STATICS S_FRONTIER S_LINES S_MARKS S_SCAN S_LOG;
    pub(super) usize: STATE_WORDS S_HEAP_HI;
}
const PAYLOAD: u64 = (1 << TAG_SHIFT) - 1;
pub const WORD: u64 = layout("WORD-BYTES");
/// The distance between the parts of a program's memory.
const APART: u64 = 1 << 39;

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
    #[inline(always)] pub fn float(f: f64) -> W { W((if f.is_nan() { CANON_NAN | f.to_bits() & 1 << 63 } else { f.to_bits() }) + (FLOAT_TAG << TAG_SHIFT)) }
    #[inline(always)] pub const fn is_float(self) -> bool { self.tag().wrapping_sub(FLOAT_TAG) < TAG_MIN - FLOAT_TAG }
    #[inline(always)] pub const fn as_float(self) -> f64 { f64::from_bits(self.0 - (FLOAT_TAG << TAG_SHIFT)) }
    #[inline(always)] pub const fn ptr(addr: u64) -> W { W(addr) }
    #[inline(always)] pub const fn is_ptr(self) -> bool { self.tag() == 0 }
    #[inline(always)] pub const fn bool(b: bool) -> W { boxed(TAG_INT, b as u64) }
    #[inline(always)] pub const fn truthy(self) -> bool { self.0 != W::ZERO.0 && self.0 != W::FALSE.0 }
    #[inline(always)] fn at(self) -> *mut u64 { self.payload() as *mut u64 }
}

pub enum Fault { Refill(u64), Error(String) }

impl From<String> for Fault { fn from(s: String) -> Fault { Fault::Error(s) } }
impl From<&str> for Fault { fn from(s: &str) -> Fault { Fault::Error(s.into()) } }

const KINDS: [&str; 7] = ["int", "float", "ptr", "fn", "sym", "nil", "list"];

pub struct Mem { state: *mut u64, statics: *mut u64, maps: [(*mut u8, usize); 5], strs: RefCell<std::collections::HashMap<Vec<u8>, W, super::Quick>>, pairs: RefCell<std::collections::HashMap<(u64, u64), W, super::Quick>>, pub kinds: [W; 7], pub made: std::cell::Cell<Option<Vec<u8>>> }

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

/// From this many bytes on, new pages cost less than writing zeros.
const BIG_ZEROS: usize = 1 << 18;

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
    pub fn new() -> Mem { Mem::at(0) }

    /// A memory nothing collects, for a text that is read once and dropped: its whole heap is free from the start.
    pub fn uncollected() -> Mem { let m = Mem::new(); m.set_st(S_LIMIT, W(m.heap().1)); m }

    /// A program's memory at fixed addresses, so an image can hold what its definitions made. With 0 the system chooses them.
    pub fn at(statics: u64) -> Mem {
        let m = Mem::reserved(statics);
        let ((lo, hi), at) = (m.heap(), |k: usize| m.maps[k].0 as u64);
        for s in 0..STATE_WORDS { m.set_st(s, W::ZERO) }
        for (s, v) in [(S_CURSOR, lo), (S_LIMIT, lo + BLOCK_BYTES), (S_HEAP_LO, lo), (S_FRONTIER, lo + BLOCK_BYTES), (S_HEAP_HI, hi),
            (S_LINES, at(1)), (S_REGS_LO, at(3) + 16), (S_REGS_TOP, at(3) + 24), (S_MARKS, at(4)), (S_LOG, at(4) + 8), (S_EPOCH, 1),
            (S_SCAN, lo + BLOCK_BYTES), (S_BUDGET, MIN_BUDGET), (S_SPENT, BLOCK_BYTES), (S_IN_REFILL, 0), (S_STATICS, m.kinds[0].payload())] {
            m.set_st(s, if s == S_CURSOR || s == S_LIMIT || s == S_REGS_LO || s == S_LOG { W(v) } else { W::uint(v) });
        }
        m.set_st(S_REFILL, W::NIL);
        m.set_st(S_OVERFLOW, W::NIL);
        for (k, w) in KINDS.into_iter().zip(m.kinds) { let at = m.alloc_static(K_STR, str_words(k.len())); assert!(at.0 == w.0); fill_str(at, k.as_bytes(), &[]) }
        m
    }

    /// The same memory before its state is written: an image brings the state of the program it holds, so a run makes none.
    pub fn reserved(statics: u64) -> Mem {
        let part = |k: u64| if statics == 0 { 0 } else { statics + k * APART };
        let bytes = HEAP_RESERVE.min(1 << (63 - room().leading_zeros()));
        let map = |k: u64, n: u64| (map_at(part(k), n), n as usize);
        let (statics, regs) = (map(0, STATIC_RESERVE), map(1, REGS_RESERVE));
        // A search for a hole stops at the first free line, which for a full heap is the one after its last.
        let maps = [map(2, bytes + BLOCK_BYTES), map(3, (bytes + BLOCK_BYTES) >> LINE_SHIFT), statics, regs, map(4, bytes / 2)];
        for (i, w) in [W::uint(0), W::uint(0), W::NIL].into_iter().enumerate() { unsafe { *(regs.0 as *mut W).add(i) = w } }
        let mut at = statics.0 as u64 + STATE_WORDS as u64 * WORD;
        let kinds = KINDS.map(|k| { let w = W::ptr(at); at += (str_words(k.len()) as u64 + 1) * WORD; w });
        Mem { state: statics.0.cast(), statics: statics.0.cast(), maps, strs: Default::default(), pairs: Default::default(), made: Default::default(), kinds }
    }

    fn heap(&self) -> (u64, u64) { let (p, n) = self.maps[0]; let lo = (p as u64).next_multiple_of(BLOCK_BYTES); (lo, lo + n as u64 - BLOCK_BYTES) }

    /// The static texts by their bytes; the names of the kinds are the first.
    fn strs(&self) -> std::cell::RefMut<'_, std::collections::HashMap<Vec<u8>, W, super::Quick>> {
        let mut t = self.strs.borrow_mut();
        if t.is_empty() { t.extend(KINDS.into_iter().zip(self.kinds).map(|(k, w)| (k.as_bytes().to_vec(), w))) }
        t
    }

    pub fn region_offset(&self, a: u64) -> u64 {
        let (lo, hi) = self.heap();
        let (sl, t) = (self.statics as u64, self.st(S_MOVED));
        if (lo..hi).contains(&a) { if t.payload() == 0 { a - lo } else if t.is_ptr() { moved(t, a).unwrap_or(a - lo) } else { unsafe { *(t.payload() as *mut W) = W::uint(a) }; self.set_st(S_MOVED, W::uint(t.payload() + WORD)); a - lo } } else if (sl..sl + STATIC_RESERVE).contains(&a) { (a - sl) | (1 << 46) } else { a }
    }

    pub fn static_pair(&self, a: W, d: W) -> W {
        *self.pairs.borrow_mut().entry((a.0, d.0)).or_insert_with(|| { let w = self.alloc_static(K_PAIR, 2); set(w, PAIR_CAR, a); set(w, PAIR_CDR, d); w })
    }
    pub fn static_str(&self, bytes: &[u8]) -> W {
        let mut t = self.strs();
        if let Some(&w) = t.get(bytes) { return w }
        let w = self.new_static_str(bytes);
        t.insert(bytes.to_vec(), w);
        w
    }
    fn new_static_str(&self, bytes: &[u8]) -> W { let w = self.alloc_static(K_STR, str_words(bytes.len())); fill_str(w, bytes, &[]); w }
    /// The texts made here from FROM on: one kept at its address in another process is not among them.
    pub fn texts(&self, from: u64) -> Vec<W> { self.strs().values().copied().filter(|w| (from..self.static_next()).contains(&w.payload())).collect() }
    /// The programs printed from now on use the text `w` itself wherever they hold a text with its bytes.
    pub fn keep_str(&self, bytes: &[u8], w: W) { self.strs().insert(bytes.to_vec(), w); }

    /// A text of N zero bytes. The whole pages of a big one are mapped anew: the system hands them out zeroed, each when it is first used.
    pub fn alloc_zeros(&self, n: usize) -> Result<W, Fault> {
        use crate::clif::pages::{map_zeros, PAGE};
        let w = self.alloc(K_STR, str_words(n))?;
        fill_str(w, &[], &[]);
        set(w, STR_LEN, W::uint(n as u64));
        let at = slot_ptr(w, STR_BYTES) as usize;
        let (first, last) = if n < BIG_ZEROS { (at + n, at + n) } else { (at.next_multiple_of(PAGE), (at + n) & !(PAGE - 1)) };
        if first < last { map_zeros(first, last - first).map_err(|e| Fault::Error(e.to_string()))? }
        unsafe { std::ptr::write_bytes(at as *mut u8, 0, first - at); std::ptr::write_bytes(last as *mut u8, 0, at + n - last) }
        Ok(w)
    }
    pub fn alloc_str(&self, bytes: &[u8]) -> Result<W, Fault> { self.alloc_cat(bytes, &[]) }
    /// The finished text B: when it finds no room it waits here, so the op that made it does not run again.
    pub fn alloc_text(&self, b: Vec<u8>) -> Result<W, Fault> { self.alloc_str(&b).inspect_err(|_| self.made.set(Some(b))) }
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
        self.fits(kind, size).ok_or_else(|| match self.st(S_IN_REFILL).payload() {
            _ if size as u64 > HDR_SIZE_MASK => Fault::Error(format!("an object of {size} words is past the largest size")),
            0 if !self.st(S_REFILL).is_ptr() => Fault::Error("the heap is spent before the collector is installed".into()),
            0 => Fault::Refill((size as u64 + 1) * WORD),
            1 => Fault::Error("the collector allocated".into()),
            _ => Fault::Error("the heap reserve is spent".into()),
        })
    }

    #[inline]
    pub fn fits(&self, kind: u64, size: usize) -> Option<W> {
        let (cur, lim, bytes) = (self.st(S_CURSOR).payload(), self.st(S_LIMIT).payload(), (size as u64 + 1) * WORD);
        if size as u64 > HDR_SIZE_MASK || cur + bytes > lim { return None }
        self.set_st(S_CURSOR, W(cur + bytes));
        self.set_st(S_ALLOCATED, W::uint(self.st(S_ALLOCATED).payload() + size as u64 + 1));
        unsafe { *(cur as *mut u64) = header(kind, size).0 }
        Some(W::ptr(cur))
    }

    pub fn static_next(&self) -> u64 { self.st(S_STATICS).payload() }
    pub fn is_static(&self, w: W) -> bool { (self.statics as u64..self.static_next()).contains(&w.payload()) }
    pub fn static_from(&self, at: u64) { self.set_st(S_STATICS, W::uint(at)) }

    /// The memory a program has made: its state and statics, its heap up to the frontier and the marks of that heap's lines.
    pub fn made(&self) -> [(u64, usize); 3] {
        let at = |s: usize| self.st(s).payload();
        let (lo, end) = (self.heap().0, at(S_FRONTIER));
        [(self.statics as u64, (self.static_next() - self.statics as u64) as usize), (lo, (end - lo) as usize), (at(S_LINES), ((end - at(S_HEAP_LO)) >> LINE_SHIFT) as usize)]
    }

    /// Tells the packer (heap-packed in qc/kernel/heap.qc) which words of the image, as it packs one that nothing was told of, the first RUNS used, a bit for each:
    /// one table for the words that all of them used, one for those that all but one used, and so on.
    pub fn used(&self, runs: &[Vec<u8>]) {
        let Some(len) = runs.first().map(Vec::len) else { return };
        let (tiers, room) = (layout("PACK-TIERS") as usize, layout("PACK-TIER") as usize);
        assert!(runs.len() <= tiers && len <= room, "the packer has no room for what the first runs used");
        for tier in 0..tiers {
            let table = unsafe { std::slice::from_raw_parts_mut((self.maps[4].0 as u64 + layout("PACK-USED")) as *mut u8, tiers * room) }[tier * room..].as_mut_ptr();
            for i in (0..len).filter(|&i| runs.iter().any(|r| r[i] != 0)) {
                let bits = (0..8).filter(|b| runs.iter().filter(|r| r[i] >> b & 1 != 0).count() + tier >= runs.len().max(1)).filter(|b| runs.iter().any(|r| r[i] >> b & 1 != 0)).fold(0, |bits, b| bits | 1 << b);
                unsafe { *table.add(i) = bits }
            }
        }
    }

    /// Maps what `made` gave, as FILE holds it from `at` on, each part on a page of its own. The heap keeps this process's end.
    pub fn map_made(&self, file: &std::fs::File, mut at: u64, lens: [usize; 3]) -> Result<(), String> {
        let (lo, end) = self.heap();
        for (to, len) in [self.statics as u64, lo, self.maps[1].0 as u64].into_iter().zip(lens) {
            crate::clif::pages::map_file(to as usize, file, at, len, true).map_err(|e| e.to_string())?;
            at += len.next_multiple_of(crate::clif::pages::PAGE) as u64;
        }
        self.set_st(S_HEAP_HI, W::uint(end));
        Ok(())
    }

    pub fn alloc_static(&self, kind: u64, size: usize) -> W {
        let at = self.static_next();
        self.static_from(at + (size as u64 + 1) * WORD);
        assert!(self.static_next() - (self.statics as u64) < STATIC_RESERVE, "the literals overflow the static region");
        unsafe { *(at as *mut u64) = header(kind, size).0 }
        W::ptr(at)
    }

    /// Writes a word of an object that may have outlived a collection: a marked object, whatever its size, goes to the log and loses its mark, so the next collection visits it.
    pub fn put(&self, w: W, i: usize, v: W) {
        let h = get(w, 0).0;
        if h >> HDR_MARK_SHIFT & 0xff != 0 {
            let log = self.st(S_LOG).payload();
            unsafe { *(log as *mut u64) = w.0 }
            self.set_st(S_LOG, W(log + WORD));
            set(w, 0, W(h & !(0xff << HDR_MARK_SHIFT)));
        }
        set(w, i, v)
    }

    #[inline(always)] pub fn is(&self, w: W, kind: u64) -> bool { w.is_ptr() && kind_of(w) == kind }

    #[inline(always)]
    pub fn int(&self, w: W) -> Option<i64> { super::int(w) }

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
/// The place of A when its hash was first taken, if A moved since: T has pairs of the new place and the old one, by the new place (heap-packed in qc/kernel/heap.qc).
fn moved(t: W, a: u64) -> Option<u64> { let (n, at) = (size_of(t) / 2, |i: usize| get(t, i).payload()); if a < at(1) || at(2 * n - 1) < a { return None } let (mut l, mut h) = (0, n - 1); while l < h { let c = (l + h) / 2; if at(2 * c + 1) < a { l = c + 1 } else { h = c } } (at(2 * l + 1) == a).then(|| at(2 * l + 2)) }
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
