//! Fast compiled symbol-based regex engine for the common ECMAScript subset (zero external crates).
//! Lowered once from `oxc_regular_expression` AST and cached per `(pattern, flags)`.
//! Returns `nil` to fall back to `qc/es-re.qc` for exotic features (lookbehind, `\p{}`, etc.).
//!
//! Symbols are UTF-16 code units in legacy (non-Unicode) mode and Unicode code points in
//! `u`/`v` mode, which mirrors ECMAScript matching units and preserves WTF-8 lone surrogates.

use std::cell::RefCell;

use oxc_regular_expression::ast::{
    BoundaryAssertionKind as B, CharacterClassContents, CharacterClassContentsKind as K,
    CharacterClassEscapeKind as E, Disjunction, LookAroundAssertionKind as L, Quantifier, Term,
};

const MAX_CP: u32 = 0x10FFFF;

#[inline(always)]
pub(super) fn case_key(cp: u32, unicode: bool) -> u32 {
    if unicode { super::re::simple_fold(cp) } else { super::re::simple_upper(cp) }
}

#[inline(always)]
pub(super) fn case_eq(a: u32, b: u32, icase: bool, unicode: bool) -> bool {
    a == b || (icase && case_key(a, unicode) == case_key(b, unicode))
}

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
        if lo > hi { return; }
        if lo < 128 {
            let end = hi.min(127);
            for c in lo..=end {
                self.ascii[(c >> 6) as usize] |= 1u64 << (c & 63);
            }
            if hi >= 128 {
                self.ranges.push((128, hi));
            }
        } else {
            self.ranges.push((lo, hi));
        }
    }
    fn add_base(&mut self, base: &[(u32, u32)], neg: bool) {
        if !neg {
            for &(lo, hi) in base {
                self.set_range(lo, hi);
            }
        } else {
            let mut cur = 0u32;
            for &(lo, hi) in base {
                if cur < lo {
                    self.set_range(cur, lo - 1);
                }
                cur = hi + 1;
            }
            if cur <= MAX_CP {
                self.set_range(cur, MAX_CP);
            }
        }
    }
    fn set_short(&mut self, k: E, neg_flag: bool, unicode_i: bool) {
        const DIGIT: &[(u32, u32)] = &[(b'0' as u32, b'9' as u32)];
        const WORD: &[(u32, u32)] = &[
            (b'0' as u32, b'9' as u32),
            (b'A' as u32, b'Z' as u32),
            (b'_' as u32, b'_' as u32),
            (b'a' as u32, b'z' as u32),
        ];
        const WORD_UI: &[(u32, u32)] = &[
            (b'0' as u32, b'9' as u32),
            (b'A' as u32, b'Z' as u32),
            (b'_' as u32, b'_' as u32),
            (b'a' as u32, b'z' as u32),
            (0x017F, 0x017F),
            (0x212A, 0x212A),
        ];
        const SPACE: &[(u32, u32)] = &[
            (0x0009, 0x000D),
            (0x0020, 0x0020),
            (0x00A0, 0x00A0),
            (0x1680, 0x1680),
            (0x2000, 0x200A),
            (0x2028, 0x2029),
            (0x202F, 0x202F),
            (0x205F, 0x205F),
            (0x3000, 0x3000),
            (0xFEFF, 0xFEFF),
        ];
        let (base, neg_kind) = match k {
            E::D => (DIGIT, false),
            E::NegativeD => (DIGIT, true),
            E::W => (if unicode_i { WORD_UI } else { WORD }, false),
            E::NegativeW => (if unicode_i { WORD_UI } else { WORD }, true),
            E::S => (SPACE, false),
            E::NegativeS => (SPACE, true),
        };
        self.add_base(base, neg_kind ^ neg_flag);
    }
    fn finalize(&mut self) {
        self.ranges.sort_unstable();
        let mut merged: Vec<(u32, u32)> = Vec::with_capacity(self.ranges.len());
        for (lo, hi) in self.ranges.drain(..) {
            if let Some(last) = merged.last_mut() && lo <= last.1.saturating_add(1) {
                if hi > last.1 { last.1 = hi; }
                continue;
            }
            merged.push((lo, hi));
        }
        self.ranges = merged;
    }
    #[inline(always)]
    fn matches_raw(&self, cp: u32) -> bool {
        if cp < 128 {
            (self.ascii[(cp >> 6) as usize] & (1u64 << (cp & 63))) != 0
        } else {
            self.ranges.binary_search_by(|&(lo, hi)| {
                if cp < lo { std::cmp::Ordering::Greater }
                else if cp > hi { std::cmp::Ordering::Less }
                else { std::cmp::Ordering::Equal }
            }).is_ok()
        }
    }
    fn matches(&self, cp: u32, icase: bool, unicode: bool) -> bool {
        let mut hit = self.matches_raw(cp);
        if !hit && icase && unicode {
            let mut eq = [0u32; 16];
            let ne = super::re::fold_equivs(cp, &mut eq);
            for &c in &eq[..ne] {
                if self.matches_raw(c) { hit = true; break; }
            }
        }
        if !hit && icase {
            let target = case_key(cp, unicode);
            let mut cands = [cp, 0, 0, 0, 0, 0, 0, 0];
            let mut n = 1usize;
            let add = |c: u32, cands: &mut [u32; 8], n: &mut usize| {
                if case_key(c, unicode) == target && *n < cands.len() && !cands[..*n].contains(&c) {
                    cands[*n] = c;
                    *n += 1;
                }
            };
            let mut i = 0usize;
            while i < n && !hit {
                let c = cands[i];
                i += 1;
                if self.matches_raw(c) { hit = true; break; }
                if let Some(ch) = char::from_u32(c) {
                    let lo: Vec<char> = ch.to_lowercase().collect();
                    if lo.len() == 1 { add(lo[0] as u32, &mut cands, &mut n); }
                    let up: Vec<char> = ch.to_uppercase().collect();
                    if up.len() == 1 { add(up[0] as u32, &mut cands, &mut n); }
                }
                if unicode {
                    let extra: &[u32] = match c {
                        0x017F | 0x0053 | 0x0073 => &[0x017F, b'S' as u32, b's' as u32],
                        0x212A | 0x004B | 0x006B => &[0x212A, b'K' as u32, b'k' as u32],
                        0x00DF | 0x1E9E => &[0x00DF, 0x1E9E],
                        0x00B5 | 0x039C | 0x03BC => &[0x00B5, 0x039C, 0x03BC],
                        0x03A3 | 0x03C2 | 0x03C3 => &[0x03A3, 0x03C2, 0x03C3],
                        0x0399 | 0x03B9 | 0x0345 | 0x1FBE => &[0x0399, 0x03B9, 0x0345, 0x1FBE],
                        0x0390 | 0x1FD3 => &[0x0390, 0x1FD3],
                        0x03B0 | 0x1FE3 => &[0x03B0, 0x1FE3],
                        0xFB05 | 0xFB06 => &[0xFB05, 0xFB06],
                        0x01C4 | 0x01C5 | 0x01C6 => &[0x01C4, 0x01C5, 0x01C6],
                        0x01C7 | 0x01C8 | 0x01C9 => &[0x01C7, 0x01C8, 0x01C9],
                        0x01CA | 0x01CB | 0x01CC => &[0x01CA, 0x01CB, 0x01CC],
                        0x01F1 | 0x01F2 | 0x01F3 => &[0x01F1, 0x01F2, 0x01F3],
                        _ => &[],
                    };
                    for &e in extra { add(e, &mut cands, &mut n); }
                }
                if self.matches_raw(target) { hit = true; break; }
                for &c in &cands[..n] {
                    if self.matches_raw(c) { hit = true; break; }
                }
            }
        }
        hit ^ self.neg
    }
}

#[inline(always)]
fn is_line_term(cp: u32) -> bool {
    matches!(cp, 0x0A | 0x0D | 0x2028 | 0x2029)
}

#[inline(always)]
fn is_word_sym(cp: u32, icase: bool, unicode: bool) -> bool {
    (cp < 128 && ((cp as u8).is_ascii_alphanumeric() || cp == b'_' as u32))
        || (icase && unicode && (cp == 0x017F || cp == 0x212A))
}

#[derive(Clone)]
enum Insn {
    Lit(Vec<u32>),
    Char(u32),
    Dot(bool),
    Class(usize),
    Anchor(u8),
    Split(usize, usize),
    Jmp(usize),
    Save(usize),
    ClearRange(usize, usize),
    Mark(usize),
    SamePos(usize),
    Backref(usize),
    Match,
}

#[derive(Clone)]
pub(super) struct Prog {
    code: Vec<Insn>,
    classes: Vec<CClass>,
    caps: usize,
    marks: usize,
    icase: bool,
    pub(super) unicode: bool,
    multiline: bool,
    anchored: bool,
    prefix: Vec<u32>,
    start_ci: Option<u32>,
    start_class: Option<usize>,
}

fn disj_nullable(d: &Disjunction<'_>) -> bool {
    d.body.iter().any(|alt| alt.body.iter().all(term_nullable))
}

fn term_nullable(t: &Term<'_>) -> bool {
    match t {
        Term::Character(_) | Term::Dot(_) | Term::CharacterClass(_)
        | Term::CharacterClassEscape(_) | Term::UnicodePropertyEscape(_) => false,
        Term::BoundaryAssertion(_) | Term::LookAroundAssertion(_) => true,
        Term::Quantifier(q) => q.min == 0 || term_nullable(&q.body),
        Term::CapturingGroup(g) => disj_nullable(&g.body),
        Term::IgnoreGroup(g) => disj_nullable(&g.body),
        Term::IndexedReference(_) | Term::NamedReference(_) => true,
    }
}

struct Compiler {
    code: Vec<Insn>,
    classes: Vec<CClass>,
    caps: usize,
    marks: usize,
    icase: bool,
    unicode: bool,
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

    fn push_char_symbols(&mut self, value: u32, mut lit: Option<&mut Vec<u32>>) {
        let mut push = |sym: u32| {
            if let Some(ref mut l) = lit {
                l.push(sym);
            } else if self.icase {
                self.code.push(Insn::Char(sym));
            } else {
                self.code.push(Insn::Lit(vec![sym]));
            }
        };
        if self.unicode {
            push(value);
        } else if value > 0xFFFF {
            let sub = value - 0x10000;
            push(0xD800 + (sub >> 10));
            push(0xDC00 + (sub & 0x3FF));
        } else {
            push(value);
        }
    }

    fn seq(&mut self, terms: &[Term<'_>]) -> Option<()> {
        let mut lit: Vec<u32> = Vec::new();
        for t in terms {
            if !self.icase && let Term::Character(c) = t {
                self.push_char_symbols(c.value, Some(&mut lit));
                continue;
            }
            if !lit.is_empty() {
                self.code.push(Insn::Lit(std::mem::take(&mut lit)));
            }
            self.term(t)?;
        }
        if !lit.is_empty() {
            self.code.push(Insn::Lit(lit));
        }
        Some(())
    }

    fn term(&mut self, t: &Term<'_>) -> Option<()> {
        match t {
            Term::Character(c) => {
                self.push_char_symbols(c.value, None);
                Some(())
            }
            Term::Dot(_) => { self.code.push(Insn::Dot(self.dotall)); Some(()) }
            Term::BoundaryAssertion(ba) => {
                let k = match ba.kind {
                    B::Start => b'^',
                    B::End => b'$',
                    B::Boundary => b'b',
                    B::NegativeBoundary => b'B',
                    B::StartBuffer | B::EndBuffer | B::EndBufferOptionalNewline => return None,
                };
                self.code.push(Insn::Anchor(k));
                Some(())
            }
            Term::CharacterClassEscape(ce) => {
                let mut cc = CClass::new(false);
                cc.set_short(ce.kind, false, self.unicode && self.icase);
                cc.finalize();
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
                        CharacterClassContents::Character(ch) => {
                            if !self.unicode && ch.value > 0xFFFF {
                                let sub = ch.value - 0x10000;
                                c.set(0xD800 + (sub >> 10));
                                c.set(0xDC00 + (sub & 0x3FF));
                            } else {
                                c.set(ch.value);
                            }
                        }
                        CharacterClassContents::CharacterClassEscape(ce) => {
                            c.set_short(ce.kind, false, self.unicode && self.icase);
                        }
                        _ => return None,
                    }
                }
                c.finalize();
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

    fn compile_body_template(&mut self, t: &Term<'_>) -> Option<Vec<Insn>> {
        let start = self.code.len();
        self.term(t)?;
        let mut body = self.code.split_off(start);
        for ins in &mut body {
            match ins {
                Insn::Split(a, b) => { *a -= start; *b -= start; }
                Insn::Jmp(t) => { *t -= start; }
                _ => {}
            }
        }
        Some(body)
    }

    fn emit_body(&mut self, tmpl: &[Insn], start_caps: usize, end_caps: usize) {
        if end_caps > start_caps {
            self.code.push(Insn::ClearRange((start_caps + 1) * 2, end_caps * 2 + 2));
        }
        let base = self.code.len();
        for ins in tmpl {
            let mut ins = ins.clone();
            match &mut ins {
                Insn::Split(a, b) => { *a += base; *b += base; }
                Insn::Jmp(t) => { *t += base; }
                _ => {}
            }
            self.code.push(ins);
        }
    }

    fn quant(&mut self, q: &Quantifier<'_>) -> Option<()> {
        let min = q.min as usize;
        let max = q.max.map(|m| m as usize);
        if min > 16 || max.is_some_and(|m| m > 32) {
            return None;
        }
        let start_caps = self.caps;
        let tmpl = self.compile_body_template(&q.body)?;
        let end_caps = self.caps;
        let guard = term_nullable(&q.body);
        for _ in 0..min {
            self.emit_body(&tmpl, start_caps, end_caps);
        }
        match max {
            Some(m) => {
                for _ in min..m {
                    let sp = self.code.len();
                    self.code.push(Insn::Split(0, 0));
                    let mark = if guard {
                        let mark = self.marks;
                        self.marks += 1;
                        self.code.push(Insn::Mark(mark));
                        Some(mark)
                    } else { None };
                    self.emit_body(&tmpl, start_caps, end_caps);
                    if let Some(mark) = mark { self.code.push(Insn::SamePos(mark)); }
                    let end = self.code.len();
                    let body_start = sp + 1;
                    let (a, b) = if q.greedy { (body_start, end) } else { (end, body_start) };
                    self.code[sp] = Insn::Split(a, b);
                }
            }
            None => {
                let mark = if guard {
                    let mark = self.marks;
                    self.marks += 1;
                    Some(mark)
                } else { None };
                let start = self.code.len();
                self.code.push(Insn::Split(0, 0));
                let body_start = self.code.len();
                if let Some(mark) = mark { self.code.push(Insn::Mark(mark)); }
                self.emit_body(&tmpl, start_caps, end_caps);
                if let Some(mark) = mark { self.code.push(Insn::SamePos(mark)); }
                self.code.push(Insn::Jmp(start));
                let end = self.code.len();
                let (a, b) = if q.greedy { (body_start, end) } else { (end, body_start) };
                self.code[start] = Insn::Split(a, b);
            }
        }
        Some(())
    }
}

fn has_legacy_escape(pat: &str) -> bool {
    let b = pat.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b'\\' {
            if b[i + 1] == b'c' { return true; }
            if (b'0'..=b'7').contains(&b[i + 1]) { return true; }
            i += 2;
        } else { i += 1; }
    }
    false
}

fn compile_prog(pat: &str, flags: &str) -> Option<Prog> {
    if flags.contains('y') || flags.contains('d') || has_legacy_escape(pat) {
        return None;
    }
    let unicode = flags.contains('u') || flags.contains('v');
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_regular_expression::LiteralParser::new(
        &allocator, pat, Some(flags), oxc_regular_expression::Options::default(),
    ).parse().ok()?;
    let mut c = Compiler {
        code: Vec::new(),
        classes: Vec::new(),
        caps: 0,
        marks: 0,
        icase: flags.contains('i'),
        unicode,
        multiline: flags.contains('m'),
        dotall: flags.contains('s'),
    };
    c.code.push(Insn::Save(0));
    c.disj(&parsed.body)?;
    c.code.push(Insn::Save(1));
    c.code.push(Insn::Match);
    let first_op = c.code.iter().find(|i| !matches!(i, Insn::Save(_)));
    let anchored = !c.multiline && matches!(first_op, Some(Insn::Anchor(b'^')));
    let (prefix, start_ci, start_class) = match first_op {
        Some(Insn::Lit(l)) => (l.clone(), None, None),
        Some(Insn::Char(b)) => (Vec::new(), Some(*b), None),
        Some(Insn::Class(id)) => (Vec::new(), None, Some(*id)),
        _ => (Vec::new(), None, None),
    };
    Some(Prog {
        code: c.code, classes: c.classes, caps: c.caps, marks: c.marks, icase: c.icase,
        unicode, multiline: c.multiline, anchored, prefix, start_ci, start_class,
    })
}

struct Bt {
    pc: usize,
    pos: usize,
    undo_len: usize,
    m_undo_len: usize,
}

#[derive(Default)]
struct Scratch {
    stack: Vec<Bt>,
    undo: Vec<(usize, isize)>,
    m_undo: Vec<(usize, isize)>,
    marks: Vec<isize>,
    saves: Vec<isize>,
}

fn slice_eq(a: &[u32], b: &[u32], icase: bool, unicode: bool) -> bool {
    if a.len() != b.len() { return false; }
    if !icase { return a == b; }
    a.iter().zip(b.iter()).all(|(&x, &y)| case_eq(x, y, true, unicode))
}

fn run_at(p: &Prog, s: &[u32], start: usize, sc: &mut Scratch) -> bool {
    let n = s.len();
    let Scratch { stack, undo, m_undo, marks, saves } = sc;
    stack.clear();
    undo.clear();
    m_undo.clear();
    let (mut pc, mut pos) = (0usize, start);
    let mut steps = 0usize;
    loop {
        steps += 1;
        if steps > 50_000_000 {
            return false;
        }
        let ok = match &p.code[pc] {
            Insn::Match => return true,
            Insn::Lit(l) => {
                if pos + l.len() <= n && slice_eq(&s[pos..pos + l.len()], l, p.icase, p.unicode) {
                    pos += l.len(); pc += 1; true
                } else { false }
            }
            Insn::Char(c) => {
                if pos < n && case_eq(s[pos], *c, p.icase, p.unicode) {
                    pos += 1; pc += 1; true
                } else { false }
            }
            Insn::Dot(dotall) => {
                if pos < n && (*dotall || !is_line_term(s[pos])) {
                    pos += 1; pc += 1; true
                } else { false }
            }
            Insn::Class(id) => {
                if pos < n && p.classes[*id].matches(s[pos], p.icase, p.unicode) {
                    pos += 1; pc += 1; true
                } else { false }
            }
            Insn::Anchor(k) => {
                let pass = match *k {
                    b'^' => pos == 0 || (p.multiline && is_line_term(s[pos - 1])),
                    b'$' => pos == n || (p.multiline && is_line_term(s[pos])),
                    b'b' => {
                        let prev = pos > 0 && is_word_sym(s[pos - 1], p.icase, p.unicode);
                        let next = pos < n && is_word_sym(s[pos], p.icase, p.unicode);
                        prev != next
                    }
                    b'B' => {
                        let prev = pos > 0 && is_word_sym(s[pos - 1], p.icase, p.unicode);
                        let next = pos < n && is_word_sym(s[pos], p.icase, p.unicode);
                        prev == next
                    }
                    _ => false,
                };
                if pass { pc += 1; true } else { false }
            }
            Insn::Split(a, b) => {
                stack.push(Bt { pc: *b, pos, undo_len: undo.len(), m_undo_len: m_undo.len() });
                pc = *a;
                true
            }
            Insn::Jmp(t) => { pc = *t; true }
            Insn::Save(i) => {
                if !stack.is_empty() {
                    undo.push((*i, saves[*i]));
                }
                saves[*i] = pos as isize;
                pc += 1;
                true
            }
            Insn::ClearRange(a, b) => {
                if !stack.is_empty() {
                    for slot in *a..*b {
                        undo.push((slot, saves[slot]));
                        saves[slot] = -1;
                    }
                } else {
                    saves[*a..*b].fill(-1);
                }
                pc += 1;
                true
            }
            Insn::Mark(id) => {
                if !stack.is_empty() {
                    m_undo.push((*id, marks[*id]));
                }
                marks[*id] = pos as isize;
                pc += 1;
                true
            }
            Insn::SamePos(id) => {
                if pos as isize == marks[*id] { false } else { pc += 1; true }
            }
            Insn::Backref(idx) => {
                let (cs, ce) = (saves[idx * 2], saves[idx * 2 + 1]);
                if cs >= 0 && ce >= cs {
                    let len = (ce - cs) as usize;
                    let pat = &s[cs as usize..ce as usize];
                    let eq = pos + len <= n && slice_eq(&s[pos..pos + len], pat, p.icase, p.unicode);
                    if eq { pos += len; pc += 1; true } else { false }
                } else { pc += 1; true }
            }
        };
        if !ok {
            let Some(bt) = stack.pop() else { return false };
            while undo.len() > bt.undo_len {
                let (slot, prev) = undo.pop().unwrap();
                saves[slot] = prev;
            }
            while m_undo.len() > bt.m_undo_len {
                let (id, prev) = m_undo.pop().unwrap();
                marks[id] = prev;
            }
            pc = bt.pc;
            pos = bt.pos;
        }
    }
}

fn skip_start(p: &Prog, s: &[u32], mut pos: usize) -> Option<usize> {
    let plen = p.prefix.len();
    if plen > 0 {
        while pos + plen <= s.len() {
            if slice_eq(&s[pos..pos + plen], &p.prefix, p.icase, p.unicode) { return Some(pos); }
            pos += 1;
        }
        return None;
    }
    if let Some(b) = p.start_ci {
        while pos < s.len() && !case_eq(s[pos], b, p.icase, p.unicode) { pos += 1; }
        return (pos < s.len()).then_some(pos);
    }
    if let Some(cid) = p.start_class {
        let cls = &p.classes[cid];
        while pos < s.len() && !cls.matches(s[pos], p.icase, p.unicode) { pos += 1; }
        return (pos < s.len()).then_some(pos);
    }
    Some(pos)
}

fn find_into(p: &Prog, s: &[u32], from: usize, sc: &mut Scratch) -> bool {
    sc.saves.resize((p.caps + 1) * 2, -1);
    sc.marks.resize(p.marks, -1);
    if p.anchored {
        sc.saves.fill(-1);
        return from == 0 && run_at(p, s, 0, sc);
    }
    let mut pos = from;
    while pos <= s.len() {
        let Some(next) = skip_start(p, s, pos) else { return false };
        pos = next;
        sc.saves.fill(-1);
        if run_at(p, s, pos, sc) { return true; }
        pos += 1;
    }
    false
}

impl Scratch {
    fn trim(&mut self) {
        const CAP: usize = 1 << 18;
        if self.stack.capacity() > CAP { self.stack.shrink_to(CAP); }
        if self.undo.capacity() > CAP { self.undo.shrink_to(CAP); }
        if self.m_undo.capacity() > CAP { self.m_undo.shrink_to(CAP); }
        if self.marks.capacity() > CAP { self.marks.shrink_to(CAP); }
        if self.saves.capacity() > CAP { self.saves.shrink_to(CAP); }
    }
}

pub(super) fn find_exec(p: &Prog, s: &[u32], from: usize) -> Option<Vec<isize>> {
    SCRATCH.with(|cell| {
        let mut sc = cell.borrow_mut();
        let out = find_into(p, s, from, &mut sc).then(|| sc.saves.clone());
        sc.trim();
        out
    })
}

pub(super) fn find_test(p: &Prog, s: &[u32], from: usize) -> bool {
    SCRATCH.with(|cell| {
        let mut sc = cell.borrow_mut();
        let out = find_into(p, s, from, &mut sc);
        sc.trim();
        out
    })
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::new(Scratch::default());
    static CACHE: RefCell<RegexCache> = RefCell::new(RegexCache::default());
}

const CACHE_MAX_ENTRIES: usize = 1024;
const CACHE_MAX_BYTES: usize = 8 << 20;

struct CacheEntry {
    pat: String,
    flags: String,
    prog: Option<Prog>,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
struct RegexCache {
    entries: Vec<CacheEntry>,
    bytes: usize,
    tick: u64,
}

impl RegexCache {
    fn retain_recent(&mut self) {
        while self.entries.len() > CACHE_MAX_ENTRIES || self.bytes > CACHE_MAX_BYTES {
            let Some((i, _)) = self.entries.iter().enumerate().min_by_key(|(_, e)| e.used) else {
                break;
            };
            let e = self.entries.swap_remove(i);
            self.bytes = self.bytes.saturating_sub(e.bytes);
        }
    }
}

impl Prog {
    fn retained_bytes(&self) -> usize {
        size_of::<Prog>()
            + self.code.capacity() * size_of::<Insn>()
            + self.classes.capacity() * size_of::<CClass>()
            + self.classes.iter().map(|c| c.ranges.capacity() * size_of::<(u32, u32)>()).sum::<usize>()
            + self.prefix.capacity() * size_of::<u32>()
    }
}

pub(super) fn with_prog<R>(pat: &str, flags: &str, f: impl FnOnce(&Prog) -> R) -> Option<R> {
    CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        cache.tick = cache.tick.wrapping_add(1);
        let tick = cache.tick;
        if let Some(e) = cache.entries.iter_mut().find(|e| e.pat == pat && e.flags == flags) {
            e.used = tick;
            return e.prog.as_ref().map(f);
        }
        let prog = compile_prog(pat, flags);
        let bytes = size_of::<CacheEntry>()
            + pat.len()
            + flags.len()
            + prog.as_ref().map_or(0, Prog::retained_bytes);
        if bytes <= CACHE_MAX_BYTES {
            cache.entries.push(CacheEntry {
                pat: pat.to_owned(),
                flags: flags.to_owned(),
                prog,
                bytes,
                used: tick,
            });
            cache.bytes += bytes;
            cache.retain_recent();
            cache.entries.iter().find(|e| e.pat == pat && e.flags == flags && e.used == tick).and_then(|e| e.prog.as_ref()).map(f)
        } else {
            prog.as_ref().map(f)
        }
    })
}
