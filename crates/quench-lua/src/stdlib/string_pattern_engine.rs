//! Core Lua 5.4 pattern-matching state machine and character class evaluator.

use quench_runtime::RootedError;

pub(super) const MAX_CAPTURES: usize = 32;
pub(super) const CAP_UNFINISHED: isize = -1;
pub(super) const CAP_POSITION: isize = -2;
const MAX_PATTERN_DEPTH: usize = 200;

#[derive(Clone, Copy)]
pub(super) struct Capture {
    pub(super) init: usize,
    pub(super) len: isize,
}

pub(super) struct MatchState<'a> {
    pub(super) src: &'a [u8],
    pub(super) pat: &'a [u8],
    pub(super) caps: Vec<Capture>,
    pub(super) depth: usize,
}

const PAIR_HEADER_OFFSET: usize = 2;
const BALANCE_STEP_LEN: usize = 4;
const BRACKET_ESCAPE_LEN: usize = 2;
const RANGE_SPEC_LEN: usize = 3;
const CONTROL_VT: u8 = 0x0B;
const CONTROL_FF: u8 = 0x0C;

impl<'a> MatchState<'a> {
    pub(super) fn match_pat(
        &mut self,
        mut s: usize,
        mut p: usize,
    ) -> Result<Option<usize>, RootedError> {
        self.depth += 1;
        if self.depth > MAX_PATTERN_DEPTH {
            return Err(RootedError::host("pattern too complex"));
        }
        let res = self.match_loop(&mut s, &mut p);
        self.depth -= 1;
        res
    }

    fn match_loop(&mut self, s: &mut usize, p: &mut usize) -> Result<Option<usize>, RootedError> {
        loop {
            let Some(&ch) = self.pat.get(*p) else {
                return Ok(Some(*s));
            };
            match ch {
                b'(' => return self.start_capture(*s, *p + 1),
                b')' => return self.end_capture(*s, *p + 1),
                b'$' if *p + 1 == self.pat.len() => return Ok((*s == self.src.len()).then_some(*s)),
                b'%' if matches!(self.pat.get(*p + 1), Some(b'b' | b'f' | b'1'..=b'9')) => {
                    if !self.match_percent_token(s, p)? {
                        return Ok(None);
                    }
                }
                _ => {
                    if let Some(done) = self.match_quantified(s, p)? {
                        return Ok(done);
                    }
                }
            }
        }
    }

    fn match_percent_token(&mut self, s: &mut usize, p: &mut usize) -> Result<bool, RootedError> {
        match self.pat[*p + 1] {
            b'b' => {
                let Some(ns) = self.match_balance(*s, *p + PAIR_HEADER_OFFSET)? else {
                    return Ok(false);
                };
                *s = ns;
                *p += BALANCE_STEP_LEN;
                Ok(true)
            }
            b'f' => self.match_frontier(*s, p),
            d => self.match_backref(s, p, d),
        }
    }

    fn match_frontier(&self, s: usize, p: &mut usize) -> Result<bool, RootedError> {
        let after = self.class_end(*p + PAIR_HEADER_OFFSET);
        let prev = if s == 0 { 0 } else { self.src[s - 1] };
        let curr = if s == self.src.len() { 0 } else { self.src[s] };
        let cls = &self.pat[*p + PAIR_HEADER_OFFSET..after];
        if match_bracket_class(prev, cls) || !match_bracket_class(curr, cls) {
            return Ok(false);
        }
        *p = after;
        Ok(true)
    }

    fn match_backref(&self, s: &mut usize, p: &mut usize, d: u8) -> Result<bool, RootedError> {
        let idx = (d - b'1') as usize;
        let Some(cap) = self.caps.get(idx).copied() else {
            return Err(RootedError::host("invalid capture index"));
        };
        if cap.len < 0 {
            return Err(RootedError::host("invalid capture index"));
        }
        let len = cap.len as usize;
        if *s + len > self.src.len() || self.src[*s..*s + len] != self.src[cap.init..cap.init + len]
        {
            return Ok(false);
        }
        *s += len;
        *p += PAIR_HEADER_OFFSET;
        Ok(true)
    }

    fn match_quantified(
        &mut self,
        s: &mut usize,
        p: &mut usize,
    ) -> Result<Option<Option<usize>>, RootedError> {
        let ep = self.class_end(*p);
        let single = *s < self.src.len() && self.single_match(self.src[*s], *p, ep);
        match self.pat.get(ep).copied() {
            Some(b'?') => {
                if single && let Some(res) = self.match_pat(*s + 1, ep + 1)? {
                    return Ok(Some(Some(res)));
                }
                *p = ep + 1;
                Ok(None)
            }
            Some(b'*') => Ok(Some(self.max_expand(*s, *p, ep)?)),
            Some(b'+') => Ok(Some(if single {
                self.max_expand(*s + 1, *p, ep)?
            } else {
                None
            })),
            Some(b'-') => Ok(Some(self.min_expand(*s, *p, ep)?)),
            _ => {
                if !single {
                    return Ok(Some(None));
                }
                *s += 1;
                *p = ep;
                Ok(None)
            }
        }
    }

    fn start_capture(&mut self, s: usize, p: usize) -> Result<Option<usize>, RootedError> {
        if self.caps.len() >= MAX_CAPTURES {
            return Err(RootedError::host("too many captures"));
        }
        let is_pos = self.pat.get(p) == Some(&b')');
        let idx = self.caps.len();
        self.caps.push(Capture {
            init: s,
            len: if is_pos { CAP_POSITION } else { CAP_UNFINISHED },
        });
        let next_p = if is_pos { p + 1 } else { p };
        let res = self.match_pat(s, next_p)?;
        if res.is_none() {
            self.caps.truncate(idx);
        }
        Ok(res)
    }

    fn end_capture(&mut self, s: usize, p: usize) -> Result<Option<usize>, RootedError> {
        let Some(idx) = self.caps.iter().rposition(|c| c.len == CAP_UNFINISHED) else {
            return Err(RootedError::host("invalid pattern capture"));
        };
        self.caps[idx].len = (s - self.caps[idx].init) as isize;
        let res = self.match_pat(s, p)?;
        if res.is_none() {
            self.caps[idx].len = CAP_UNFINISHED;
        }
        Ok(res)
    }

    fn match_balance(&self, mut s: usize, p: usize) -> Result<Option<usize>, RootedError> {
        if p + 1 >= self.pat.len() {
            return Err(RootedError::host(
                "malformed pattern (missing arguments to '%b')",
            ));
        }
        let (open, close) = (self.pat[p], self.pat[p + 1]);
        if self.src.get(s) != Some(&open) {
            return Ok(None);
        }
        let mut count = 1_usize;
        s += 1;
        while s < self.src.len() {
            if self.src[s] == close {
                count -= 1;
                if count == 0 {
                    return Ok(Some(s + 1));
                }
            } else if self.src[s] == open {
                count += 1;
            }
            s += 1;
        }
        Ok(None)
    }

    fn class_end(&self, mut p: usize) -> usize {
        let ch = self.pat[p];
        p += 1;
        if ch == b'%' {
            return (p + 1).min(self.pat.len());
        }
        if ch == b'[' {
            if self.pat.get(p) == Some(&b'^') {
                p += 1;
            }
            while p < self.pat.len() {
                if self.pat[p] == b'%' && p + 1 < self.pat.len() {
                    p += BRACKET_ESCAPE_LEN;
                    continue;
                }
                p += 1;
                if self.pat[p - 1] == b']' {
                    break;
                }
            }
        }
        p
    }

    fn max_expand(&mut self, s: usize, p: usize, ep: usize) -> Result<Option<usize>, RootedError> {
        let mut i = 0_isize;
        while s + (i as usize) < self.src.len()
            && self.single_match(self.src[s + i as usize], p, ep)
        {
            i += 1;
        }
        while i >= 0 {
            if let Some(res) = self.match_pat(s + i as usize, ep + 1)? {
                return Ok(Some(res));
            }
            i -= 1;
        }
        Ok(None)
    }

    fn min_expand(
        &mut self,
        mut s: usize,
        p: usize,
        ep: usize,
    ) -> Result<Option<usize>, RootedError> {
        loop {
            if let Some(res) = self.match_pat(s, ep + 1)? {
                return Ok(Some(res));
            }
            if s < self.src.len() && self.single_match(self.src[s], p, ep) {
                s += 1;
            } else {
                return Ok(None);
            }
        }
    }

    fn single_match(&self, c: u8, p: usize, ep: usize) -> bool {
        match self.pat[p] {
            b'.' => true,
            b'%' => match_class(c, self.pat[p + 1]),
            b'[' => match_bracket_class(c, &self.pat[p..ep]),
            lit => c == lit,
        }
    }
}

fn match_bracket_class(c: u8, cls: &[u8]) -> bool {
    let mut i = 1_usize;
    let invert = if cls.get(i) == Some(&b'^') {
        i += 1;
        true
    } else {
        false
    };
    let end = cls.len().saturating_sub(1);
    let mut hit = false;
    while i < end {
        if cls[i] == b'%' && i + 1 < end {
            hit |= match_class(c, cls[i + 1]);
            i += BRACKET_ESCAPE_LEN;
        } else if i + BRACKET_ESCAPE_LEN < end && cls[i + 1] == b'-' {
            hit |= c >= cls[i] && c <= cls[i + BRACKET_ESCAPE_LEN];
            i += RANGE_SPEC_LEN;
        } else {
            hit |= c == cls[i];
            i += 1;
        }
    }
    hit ^ invert
}

type CharPred = fn(u8) -> bool;

fn is_lua_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | CONTROL_VT | CONTROL_FF)
}

const CLASS_PREDS: &[(u8, CharPred)] = &[
    (b'a', |c| c.is_ascii_alphabetic()),
    (b'c', |c| c.is_ascii_control()),
    (b'd', |c| c.is_ascii_digit()),
    (b'g', |c| c.is_ascii_graphic()),
    (b'l', |c| c.is_ascii_lowercase()),
    (b'p', |c| c.is_ascii_punctuation()),
    (b's', is_lua_space),
    (b'u', |c| c.is_ascii_uppercase()),
    (b'w', |c| c.is_ascii_alphanumeric()),
    (b'x', |c| c.is_ascii_hexdigit()),
    (b'z', |c| c == 0),
];

fn match_class(c: u8, cl: u8) -> bool {
    let lower = cl.to_ascii_lowercase();
    let Some(&(_, pred)) = CLASS_PREDS.iter().find(|&&(k, _)| k == lower) else {
        return c == cl;
    };
    let hit = pred(c);
    if cl.is_ascii_uppercase() { !hit } else { hit }
}
