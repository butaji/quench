//! Fast compiled bytecode regex engine for the common ECMAScript subset (zero external crates).
//! Lowered once from `oxc_regular_expression` AST and cached per `(pattern, flags)`.
//! Returns `nil` to fall back to `qc/es-re.qc` for exotic features (lookbehind, `\p{}`, etc.).

use std::cell::RefCell;
use std::collections::HashMap;

use oxc_regular_expression::ast::{
    BoundaryAssertionKind as B, CharacterClassContents, CharacterClassContentsKind as K,
    CharacterClassEscapeKind as E, Disjunction, LookAroundAssertionKind as L, Quantifier, Term,
};

use crate::value::Value;
use crate::vm::{Args, Vm};

use super::rt::{farg, ret1, str_arg};

#[derive(Clone)]
struct CClass {
    neg: bool,
    ascii: [u64; 2],
    ranges: Vec<(u32, u32)>,
}

impl CClass {
    fn new(neg: bool) -> Self {
        Self { neg, ascii: [0; 2], ranges: Vec::new() }
    }
    fn set(&mut self, cp: u32) {
        if cp < 128 {
            self.ascii[(cp >> 6) as usize] |= 1u64 << (cp & 63);
        } else {
            self.ranges.push((cp, cp));
        }
    }
    fn set_range(&mut self, lo: u32, hi: u32) {
        if hi < 128 {
            for c in lo..=hi {
                self.set(c);
            }
        } else {
            self.ranges.push((lo, hi));
        }
    }
    fn set_short(&mut self, k: E, neg_flag: bool) {
        let pos = matches!(k, E::D | E::W | E::S);
        let flip = !pos ^ neg_flag;
        if !flip {
            match k {
                E::D | E::NegativeD => self.set_range(b'0' as u32, b'9' as u32),
                E::W | E::NegativeW => {
                    self.set_range(b'0' as u32, b'9' as u32);
                    self.set_range(b'A' as u32, b'Z' as u32);
                    self.set_range(b'a' as u32, b'z' as u32);
                    self.set(b'_' as u32);
                }
                E::S | E::NegativeS => {
                    for &c in &[9u32, 10, 11, 12, 13, 32, 0xA0] {
                        self.set(c);
                    }
                }
            }
        } else {
            let mut inner = CClass::new(false);
            let base = match k {
                E::D | E::NegativeD => E::D,
                E::W | E::NegativeW => E::W,
                E::S | E::NegativeS => E::S,
            };
            inner.set_short(base, false);
            for c in 0..128u32 {
                if !inner.matches_raw(c) {
                    self.set(c);
                }
            }
        }
    }
    #[inline(always)]
    fn matches_raw(&self, cp: u32) -> bool {
        if cp < 128 {
            (self.ascii[(cp >> 6) as usize] & (1u64 << (cp & 63))) != 0
        } else {
            self.ranges.iter().any(|&(lo, hi)| cp >= lo && cp <= hi)
        }
    }
    #[inline(always)]
    fn matches(&self, cp: u32, icase: bool) -> bool {
        let hit = self.matches_raw(cp)
            || (icase && cp < 128 && self.matches_raw(flip_ascii_case(cp)));
        hit ^ self.neg
    }
}

#[inline(always)]
fn flip_ascii_case(cp: u32) -> u32 {
    if (b'A' as u32..=b'Z' as u32).contains(&cp) { cp + 32 }
    else if (b'a' as u32..=b'z' as u32).contains(&cp) { cp - 32 }
    else { cp }
}

#[inline(always)]
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[derive(Clone)]
enum Insn {
    Byte(u8),
    ByteCI(u8),
    Lit(Vec<u8>),
    Dot(bool),
    Class(usize),
    Anchor(u8),
    Split(usize, usize),
    Jmp(usize),
    Save(usize),
    Backref(usize),
    Match,
}

#[derive(Clone)]
struct Prog {
    code: Vec<Insn>,
    classes: Vec<CClass>,
    caps: usize,
    icase: bool,
    multiline: bool,
    anchored: bool,
    prefix: Vec<u8>,
}

struct Compiler {
    code: Vec<Insn>,
    classes: Vec<CClass>,
    caps: usize,
    icase: bool,
    multiline: bool,
    dotall: bool,
}

impl Compiler {
    fn disj(&mut self, d: &Disjunction<'_>) -> Option<()> {
        if d.body.len() == 1 {
            return self.seq(&d.body[0].body);
        }
        let mut jumps = Vec::new();
        for (idx, alt) in d.body.iter().enumerate() {
            let last = idx + 1 == d.body.len();
            if !last {
                let sp = self.code.len();
                self.code.push(Insn::Split(sp + 1, 0));
                self.seq(&alt.body)?;
                let j = self.code.len();
                self.code.push(Insn::Jmp(0));
                jumps.push(j);
                let next = self.code.len();
                if let Insn::Split(_, ref mut b) = self.code[sp] { *b = next; }
            } else {
                self.seq(&alt.body)?;
            }
        }
        let end = self.code.len();
        for j in jumps {
            if let Insn::Jmp(ref mut t) = self.code[j] { *t = end; }
        }
        Some(())
    }

    fn seq(&mut self, terms: &[Term<'_>]) -> Option<()> {
        let mut lit = Vec::new();
        for t in terms {
            if let Term::Character(c) = t && !self.icase && let Some(ch) = char::from_u32(c.value) {
                let mut buf = [0u8; 4];
                lit.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                continue;
            }
            if !lit.is_empty() {
                self.flush_lit(&mut lit);
            }
            self.term(t)?;
        }
        self.flush_lit(&mut lit);
        Some(())
    }

    fn flush_lit(&mut self, lit: &mut Vec<u8>) {
        if lit.len() == 1 {
            self.code.push(Insn::Byte(lit[0]));
        } else if !lit.is_empty() {
            self.code.push(Insn::Lit(std::mem::take(lit)));
        }
        lit.clear();
    }

    fn term(&mut self, t: &Term<'_>) -> Option<()> {
        match t {
            Term::Character(c) if c.value < 128 => {
                let b = c.value as u8;
                self.code.push(if self.icase && b.is_ascii_alphabetic() {
                    Insn::ByteCI(b.to_ascii_lowercase())
                } else { Insn::Byte(b) });
                Some(())
            }
            Term::Character(c) if !self.icase => {
                let ch = char::from_u32(c.value)?;
                let mut buf = [0u8; 4];
                self.code.push(Insn::Lit(ch.encode_utf8(&mut buf).as_bytes().to_vec()));
                Some(())
            }
            Term::Dot(_) => { self.code.push(Insn::Dot(self.dotall)); Some(()) }
            Term::BoundaryAssertion(ba) => {
                let k = match ba.kind {
                    B::Start | B::StartBuffer => b'^',
                    B::End | B::EndBuffer | B::EndBufferOptionalNewline => b'$',
                    B::Boundary => b'b',
                    B::NegativeBoundary => b'B',
                };
                self.code.push(Insn::Anchor(k));
                Some(())
            }
            Term::CharacterClassEscape(ce) => {
                let mut cc = CClass::new(false);
                cc.set_short(ce.kind, false);
                let id = self.classes.len();
                self.classes.push(cc);
                self.code.push(Insn::Class(id));
                Some(())
            }
            Term::CharacterClass(cc) if cc.kind == K::Union => {
                let mut c = CClass::new(cc.negative);
                for el in &cc.body {
                    match el {
                        CharacterClassContents::CharacterClassRange(r) => {
                            c.set_range(r.min.value, r.max.value);
                        }
                        CharacterClassContents::Character(ch) => c.set(ch.value),
                        CharacterClassContents::CharacterClassEscape(ce) => c.set_short(ce.kind, false),
                        _ => return None,
                    }
                }
                let id = self.classes.len();
                self.classes.push(c);
                self.code.push(Insn::Class(id));
                Some(())
            }
            Term::CapturingGroup(g) => {
                self.caps += 1;
                let idx = self.caps;
                self.code.push(Insn::Save(idx * 2));
                self.disj(&g.body)?;
                self.code.push(Insn::Save(idx * 2 + 1));
                Some(())
            }
            Term::IgnoreGroup(g) if g.modifiers.is_none() => self.disj(&g.body),
            Term::Quantifier(q) => self.quant(q),
            Term::IndexedReference(r) => { self.code.push(Insn::Backref(r.index as usize)); Some(()) }
            Term::LookAroundAssertion(la) if matches!(la.kind, L::Lookahead | L::NegativeLookahead) => None,
            _ => None,
        }
    }

    fn quant(&mut self, q: &Quantifier<'_>) -> Option<()> {
        let min = q.min as usize;
        let max = q.max.map(|m| m as usize);
        if min > 16 || max.is_some_and(|m| m > 32) {
            return None;
        }
        for _ in 0..min {
            self.term(&q.body)?;
        }
        match max {
            Some(m) => {
                for _ in min..m {
                    let sp = self.code.len();
                    self.code.push(Insn::Split(0, 0));
                    self.term(&q.body)?;
                    let end = self.code.len();
                    let (a, b) = if q.greedy { (sp + 1, end) } else { (end, sp + 1) };
                    self.code[sp] = Insn::Split(a, b);
                }
            }
            None => {
                let start = self.code.len();
                let sp = start;
                self.code.push(Insn::Split(0, 0));
                self.term(&q.body)?;
                self.code.push(Insn::Jmp(start));
                let end = self.code.len();
                let (a, b) = if q.greedy { (sp + 1, end) } else { (end, sp + 1) };
                self.code[sp] = Insn::Split(a, b);
            }
        }
        Some(())
    }
}

fn compile_prog(pat: &str, flags: &str) -> Option<Prog> {
    if flags.contains('u') || flags.contains('v') || flags.contains('y') {
        return None;
    }
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_regular_expression::LiteralParser::new(
        &allocator, pat, Some(flags), oxc_regular_expression::Options::default(),
    ).parse().ok()?;
    let mut c = Compiler {
        code: Vec::new(),
        classes: Vec::new(),
        caps: 0,
        icase: flags.contains('i'),
        multiline: flags.contains('m'),
        dotall: flags.contains('s'),
    };
    c.code.push(Insn::Save(0));
    c.disj(&parsed.body)?;
    c.code.push(Insn::Save(1));
    c.code.push(Insn::Match);
    let anchored = !c.multiline && matches!(c.code.get(1), Some(Insn::Anchor(b'^')));
    let prefix = match c.code.get(1) {
        Some(Insn::Lit(l)) => l.clone(),
        Some(Insn::Byte(b)) => vec![*b],
        _ => Vec::new(),
    };
    Some(Prog { code: c.code, classes: c.classes, caps: c.caps, icase: c.icase, multiline: c.multiline, anchored, prefix })
}

struct Bt {
    pc: usize,
    pos: usize,
    saves: Vec<isize>,
}

fn run_at(p: &Prog, s: &[u8], start: usize, saves: &mut [isize]) -> bool {
    let n = s.len();
    let mut stack: Vec<Bt> = Vec::with_capacity(16);
    let (mut pc, mut pos) = (0usize, start);
    let mut steps = 0usize;
    loop {
        steps += 1;
        if steps > 100_000 {
            return false;
        }
        let ok = match &p.code[pc] {
            Insn::Match => return true,
            Insn::Byte(b) => if pos < n && s[pos] == *b { pos += 1; pc += 1; true } else { false },
            Insn::ByteCI(b) => if pos < n && s[pos].to_ascii_lowercase() == *b { pos += 1; pc += 1; true } else { false },
            Insn::Lit(l) => {
                if pos + l.len() <= n && &s[pos..pos + l.len()] == l.as_slice() {
                    pos += l.len(); pc += 1; true
                } else { false }
            }
            Insn::Dot(dotall) => {
                if pos < n && (*dotall || !matches!(s[pos], b'\n' | b'\r')) {
                    pos += 1; pc += 1; true
                } else { false }
            }
            Insn::Class(id) => {
                if pos < n && p.classes[*id].matches(s[pos] as u32, p.icase) {
                    pos += 1; pc += 1; true
                } else { false }
            }
            Insn::Anchor(k) => {
                let pass = match *k {
                    b'^' => pos == 0 || (p.multiline && matches!(s[pos - 1], b'\n' | b'\r')),
                    b'$' => pos == n || (p.multiline && matches!(s[pos], b'\n' | b'\r')),
                    b'b' => {
                        let prev = pos > 0 && is_word_byte(s[pos - 1]);
                        let next = pos < n && is_word_byte(s[pos]);
                        prev != next
                    }
                    b'B' => {
                        let prev = pos > 0 && is_word_byte(s[pos - 1]);
                        let next = pos < n && is_word_byte(s[pos]);
                        prev == next
                    }
                    _ => false,
                };
                if pass { pc += 1; true } else { false }
            }
            Insn::Split(a, b) => {
                stack.push(Bt { pc: *b, pos, saves: saves.to_vec() });
                pc = *a;
                true
            }
            Insn::Jmp(t) => { pc = *t; true }
            Insn::Save(i) => { saves[*i] = pos as isize; pc += 1; true }
            Insn::Backref(idx) => {
                let (cs, ce) = (saves[idx * 2], saves[idx * 2 + 1]);
                if cs >= 0 && ce >= cs {
                    let len = (ce - cs) as usize;
                    let pat = &s[cs as usize..ce as usize];
                    let eq = if pos + len <= n {
                        if p.icase { s[pos..pos + len].eq_ignore_ascii_case(pat) } else { &s[pos..pos + len] == pat }
                    } else { false };
                    if eq { pos += len; pc += 1; true } else { false }
                } else { pc += 1; true }
            }
        };
        if !ok {
            let Some(bt) = stack.pop() else { return false };
            pc = bt.pc;
            pos = bt.pos;
            saves.copy_from_slice(&bt.saves);
        }
    }
}

fn find_exec(p: &Prog, s: &[u8], from: usize) -> Option<Vec<isize>> {
    let mut saves = vec![-1isize; (p.caps + 1) * 2];
    if p.anchored {
        return (from == 0 && run_at(p, s, 0, &mut saves)).then_some(saves);
    }
    let mut pos = from;
    while pos <= s.len() {
        if !p.prefix.is_empty() {
            let first = p.prefix[0];
            if let Some(off) = s[pos..].iter().position(|&b| b == first) {
                pos += off;
            } else {
                return None;
            }
        }
        saves.fill(-1);
        if run_at(p, s, pos, &mut saves) {
            return Some(saves);
        }
        pos += 1;
    }
    None
}

thread_local! {
    static CACHE: RefCell<HashMap<(String, String), Option<Prog>>> = RefCell::new(HashMap::new());
}

/// `(js-re-exec-fast pat flags subj start)`:
/// returns `nil` if pattern needs `qc/es-re.qc` fallback, `false` on no match,
/// or a 0-based JS array `[match0, cap1, ...]` with `.index = start` and `.length = ncaps+1`.
pub(super) fn js_re_exec_fast(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (pat, flags, subj_bytes) = (str_arg(vm, a, 0).into_owned(), str_arg(vm, a, 1).into_owned(), str_arg(vm, a, 2).into_owned());
    let start_u16 = farg(vm, a, 3).max(0.0) as usize;
    let subj = subj_bytes.as_bytes();
    let is_ascii = subj.is_ascii();
    let byte_start = if is_ascii {
        start_u16
    } else {
        let mut u16_pos = 0usize;
        let mut found = None;
        for (bi, ch) in subj_bytes.char_indices() {
            if u16_pos >= start_u16 { found = Some(bi); break; }
            u16_pos += ch.len_utf16();
        }
        if let Some(bi) = found { bi } else if u16_pos >= start_u16 { subj.len() } else { return ret1(vm, a, Value::FALSE); }
    };
    let res = CACHE.with(|c| {
        let mut map = c.borrow_mut();
        let entry = map.entry((pat, flags)).or_insert_with_key(|(p, f)| compile_prog(p, f));
        let prog = entry.as_ref()?;
        Some(find_exec(prog, subj, byte_start))
    });
    let Some(matched) = res else {
        return ret1(vm, a, Value::NIL);
    };
    let Some(saves) = matched else {
        return ret1(vm, a, Value::FALSE);
    };
    let n = saves.len() / 2;
    let tbl = vm.heap.table(0, n + 2);
    for i in 0..n {
        let (cs, ce) = (saves[i * 2], saves[i * 2 + 1]);
        let v = if cs >= 0 && ce >= cs {
            vm.heap.str_value(&subj[cs as usize..ce as usize])
        } else {
            Value::NIL
        };
        let _ = vm.raw_set(Value::ptr(crate::value::TAG_TABLE, tbl), Value::int(i as i64), v, crate::heap::table::Grow::Follow);
    }
    let tv = Value::ptr(crate::value::TAG_TABLE, tbl);
    let idx_u16 = if is_ascii { saves[0] as usize } else { subj_bytes[..saves[0] as usize].encode_utf16().count() };
    let k_idx = vm.heap.str_value(b"index");
    let k_len = vm.heap.str_value(b"length");
    let _ = vm.raw_set(tv, k_idx, Value::int(idx_u16 as i64), crate::heap::table::Grow::Create);
    let _ = vm.raw_set(tv, k_len, Value::int(n as i64), crate::heap::table::Grow::Create);
    ret1(vm, a, tv)
}
