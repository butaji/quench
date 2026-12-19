//! Lua 5.4 patterns, the matcher of `lstrlib.c` over bytes: the one matcher behind `find`,
//! `match`, `gmatch` and `gsub`. Pure: it reads the subject and the pattern and reports the
//! positions and captures of a match; the library turns those into Lua values.

/// Captures one pattern may hold (`LUA_MAXCAPTURES`).
pub const MAX_CAPTURES: usize = 32;
/// Nesting of the matcher's recursion (`MAXCCALLS`): deeper patterns are too complex.
const MAX_DEPTH: usize = 200;
pub const ESCAPE: u8 = b'%';
const ANY: u8 = b'.';
const ANCHOR: u8 = b'^';
const END_ANCHOR: u8 = b'$';
const OPEN: u8 = b'(';
const CLOSE: u8 = b')';
const SET_OPEN: u8 = b'[';
const SET_CLOSE: u8 = b']';
const NEGATE: u8 = b'^';
const RANGE: u8 = b'-';
const OPTIONAL: u8 = b'?';
const ONE_OR_MORE: u8 = b'+';
const ZERO_OR_MORE: u8 = b'*';
const LAZY: u8 = b'-';
/// An escape and its letter or digit: `%b`, `%f` and `%1`..`%9` are two bytes.
const ESCAPE_LEN: usize = 2;
/// `%bxy` is an escape and two delimiters.
const BALANCE_LEN: usize = 4;
/// `()` is a position capture: two bytes, where a plain `(` is one.
const POSITION_LEN: usize = 2;
const OPEN_LEN: usize = 1;

/// A capture while matching: unfinished, a position `()`, or a closed span.
#[derive(Clone, Copy, Debug)]
enum Cap {
    Open { start: usize },
    Position { at: usize },
    Span { start: usize, len: usize },
}

/// A capture of a finished match, as indices into the subject (`Position` is 0-based).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Capture {
    Span { start: usize, end: usize },
    Position(usize),
}

/// A successful match: the subject range it covers and its captures.
#[derive(Clone, Copy, Debug)]
pub struct Match {
    pub start: usize,
    pub end: usize,
    len: usize,
    caps: [Capture; MAX_CAPTURES],
}

impl Match {
    pub fn captures(&self) -> &[Capture] {
        &self.caps[..self.len]
    }
}

pub type Failure = String;
/// `Ok(Some(end))` when the pattern matches to `end`; `Ok(None)` when it does not match here.
type Step = Result<Option<usize>, Failure>;

/// One step of the matcher: keep going at `(s, p)`, or finish with the result.
enum Flow {
    Go(usize, usize),
    Done(Option<usize>),
}

/// Matches `pat` (no leading `^`) against `src` starting exactly at `s`.
pub fn match_here(src: &[u8], pat: &[u8], s: usize) -> Result<Option<Match>, Failure> {
    State::new(src, pat).try_at(s)
}

/// Finds the first match of `pat` in `src` at or after `init`. A leading `^` anchors it there.
pub fn find(src: &[u8], pat: &[u8], init: usize) -> Result<Option<Match>, Failure> {
    let (anchored, body) = match pat.split_first() {
        Some((&ANCHOR, rest)) => (true, rest),
        _ => (false, pat),
    };
    let mut ms = State::new(src, body);
    for s in init..=src.len() {
        if let Some(m) = ms.try_at(s)? {
            return Ok(Some(m));
        }
        if anchored {
            break;
        }
    }
    Ok(None)
}

struct State<'a> {
    src: &'a [u8],
    pat: &'a [u8],
    level: usize,
    depth: usize,
    caps: [Cap; MAX_CAPTURES],
}

impl<'a> State<'a> {
    fn new(src: &'a [u8], pat: &'a [u8]) -> State<'a> {
        State { src, pat, level: 0, depth: 0, caps: [Cap::Span { start: 0, len: 0 }; MAX_CAPTURES] }
    }

    fn try_at(&mut self, s: usize) -> Result<Option<Match>, Failure> {
        self.level = 0;
        self.depth = 0;
        match self.do_match(s, 0)? {
            None => Ok(None),
            Some(end) => self.finish(s, end).map(Some),
        }
    }

    fn finish(&self, start: usize, end: usize) -> Result<Match, Failure> {
        let mut caps = [Capture::Position(0); MAX_CAPTURES];
        for (out, cap) in caps.iter_mut().zip(&self.caps[..self.level]) {
            *out = match *cap {
                Cap::Open { .. } => return Err("unfinished capture".to_string()),
                Cap::Position { at } => Capture::Position(at),
                Cap::Span { start, len } => Capture::Span { start, end: start + len },
            };
        }
        Ok(Match { start, end, len: self.level, caps })
    }

    /// The recursion of the matcher, bounded by `MAX_DEPTH`.
    fn do_match(&mut self, s: usize, p: usize) -> Step {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("pattern too complex".to_string());
        }
        let result = self.run(s, p);
        self.depth -= 1;
        result
    }

    /// Runs the pattern from `(s, p)`; the plain single-character steps loop here, not recurse.
    fn run(&mut self, mut s: usize, mut p: usize) -> Step {
        loop {
            if p == self.pat.len() {
                return Ok(Some(s));
            }
            let flow = match (self.pat[p], self.pat.get(p + 1).copied()) {
                (OPEN, next) => return self.start_capture(s, p, next == Some(CLOSE)),
                (CLOSE, _) => return self.end_capture(s, p),
                (END_ANCHOR, _) if p + 1 == self.pat.len() => {
                    return Ok((s == self.src.len()).then_some(s));
                }
                (ESCAPE, Some(b'b')) => self.balance(s, p)?,
                (ESCAPE, Some(b'f')) => self.frontier(s, p)?,
                (ESCAPE, Some(d)) if d.is_ascii_digit() => self.back_reference(s, p, d)?,
                _ => self.single(s, p)?,
            };
            match flow {
                Flow::Go(ns, np) => (s, p) = (ns, np),
                Flow::Done(result) => return Ok(result),
            }
        }
    }

    fn start_capture(&mut self, s: usize, p: usize, position: bool) -> Step {
        if self.level == MAX_CAPTURES {
            return Err("too many captures".to_string());
        }
        self.caps[self.level] = if position { Cap::Position { at: s } } else { Cap::Open { start: s } };
        self.level += 1;
        let next = p + if position { POSITION_LEN } else { OPEN_LEN };
        let result = self.do_match(s, next)?;
        if result.is_none() {
            self.level -= 1;
        }
        Ok(result)
    }

    fn end_capture(&mut self, s: usize, p: usize) -> Step {
        let (l, start) = self.open_capture()?;
        self.caps[l] = Cap::Span { start, len: s - start };
        let result = self.do_match(s, p + 1)?;
        if result.is_none() {
            self.caps[l] = Cap::Open { start };
        }
        Ok(result)
    }

    /// The innermost unfinished capture (its index and start), which `)` closes.
    fn open_capture(&self) -> Result<(usize, usize), Failure> {
        (0..self.level)
            .rev()
            .find_map(|l| match self.caps[l] {
                Cap::Open { start } => Some((l, start)),
                _ => None,
            })
            .ok_or_else(|| "invalid pattern capture".to_string())
    }

    /// `%1`..`%9`: the text of an earlier closed capture, again, at `s`. A position capture
    /// never matches.
    fn back_reference(&self, s: usize, p: usize, digit: u8) -> Result<Flow, Failure> {
        let l = self.check_capture(digit)?;
        let Cap::Span { start, len } = self.caps[l] else {
            return Ok(Flow::Done(None));
        };
        let again = self.src.len() - s >= len && self.src[start..start + len] == self.src[s..s + len];
        Ok(if again { Flow::Go(s + len, p + ESCAPE_LEN) } else { Flow::Done(None) })
    }

    fn check_capture(&self, digit: u8) -> Result<usize, Failure> {
        let index = i32::from(digit) - i32::from(b'1');
        if index < 0 || index as usize >= self.level || matches!(self.caps[index as usize], Cap::Open { .. }) {
            return Err(format!("invalid capture index %{}", index + 1));
        }
        Ok(index as usize)
    }

    /// `%bxy`: a balanced run from `x` to its matching `y`.
    fn balance(&self, s: usize, p: usize) -> Result<Flow, Failure> {
        if p + BALANCE_LEN - 1 >= self.pat.len() {
            return Err("malformed pattern (missing arguments to '%b')".to_string());
        }
        let (open, close) = (self.pat[p + 2], self.pat[p + 3]);
        if self.src.get(s) != Some(&open) {
            return Ok(Flow::Done(None));
        }
        let mut depth = 1usize;
        for (i, &c) in self.src.iter().enumerate().skip(s + 1) {
            if c == close {
                depth -= 1;
                if depth == 0 {
                    return Ok(Flow::Go(i + 1, p + BALANCE_LEN));
                }
            } else if c == open {
                depth += 1;
            }
        }
        Ok(Flow::Done(None))
    }

    /// `%f[set]`: an empty match where the previous byte is outside the set and the next is in.
    fn frontier(&self, s: usize, p: usize) -> Result<Flow, Failure> {
        let set = p + ESCAPE_LEN;
        if self.pat.get(set) != Some(&SET_OPEN) {
            return Err("missing '[' after '%f' in pattern".to_string());
        }
        let end = self.class_end(set)?;
        let prev = if s == 0 { 0 } else { self.src[s - 1] };
        let cur = self.src.get(s).copied().unwrap_or(0);
        let entered = !self.in_set(prev, set, end - 1) && self.in_set(cur, set, end - 1);
        Ok(if entered { Flow::Go(s, end) } else { Flow::Done(None) })
    }

    /// One pattern item with an optional quantifier, matched against the subject.
    fn single(&mut self, s: usize, p: usize) -> Result<Flow, Failure> {
        let ep = self.class_end(p)?;
        let hit = self.single_at(s, p, ep);
        match self.pat.get(ep).copied() {
            Some(OPTIONAL) => {
                if hit {
                    if let Some(end) = self.do_match(s + 1, ep + 1)? {
                        return Ok(Flow::Done(Some(end)));
                    }
                }
                Ok(Flow::Go(s, ep + 1))
            }
            Some(ONE_OR_MORE) => Ok(Flow::Done(if hit { self.max_expand(s + 1, p, ep)? } else { None })),
            Some(ZERO_OR_MORE) => Ok(Flow::Done(self.max_expand(s, p, ep)?)),
            Some(LAZY) => Ok(Flow::Done(self.min_expand(s, p, ep)?)),
            _ if hit => Ok(Flow::Go(s + 1, ep)),
            _ => Ok(Flow::Done(None)),
        }
    }

    /// The longest run of the item at `(p, ep)` from `s`, then the rest of the pattern, backing
    /// off one byte at a time.
    fn max_expand(&mut self, s: usize, p: usize, ep: usize) -> Step {
        let mut n = 0;
        while self.single_at(s + n, p, ep) {
            n += 1;
        }
        loop {
            if let Some(end) = self.do_match(s + n, ep + 1)? {
                return Ok(Some(end));
            }
            if n == 0 {
                return Ok(None);
            }
            n -= 1;
        }
    }

    /// The shortest run: the rest of the pattern first, then one more item at a time.
    fn min_expand(&mut self, mut s: usize, p: usize, ep: usize) -> Step {
        loop {
            if let Some(end) = self.do_match(s, ep + 1)? {
                return Ok(Some(end));
            }
            if !self.single_at(s, p, ep) {
                return Ok(None);
            }
            s += 1;
        }
    }

    /// Whether the item at `(p, ep)` matches the byte at `s` (false past the subject's end).
    fn single_at(&self, s: usize, p: usize, ep: usize) -> bool {
        let Some(&c) = self.src.get(s) else {
            return false;
        };
        match self.pat[p] {
            ANY => true,
            ESCAPE => match_class(c, self.pat[p + 1]),
            SET_OPEN => self.in_set(c, p, ep - 1),
            literal => literal == c,
        }
    }

    /// The index just past the item that starts at `p`.
    fn class_end(&self, p: usize) -> Result<usize, Failure> {
        let mut q = p + 1;
        match self.pat[p] {
            ESCAPE => {
                if q >= self.pat.len() {
                    return Err("malformed pattern (ends with '%')".to_string());
                }
                Ok(q + 1)
            }
            SET_OPEN => {
                if self.pat.get(q) == Some(&NEGATE) {
                    q += 1;
                }
                loop {
                    if q >= self.pat.len() {
                        return Err("malformed pattern (missing ']')".to_string());
                    }
                    let c = self.pat[q];
                    q += 1;
                    if c == ESCAPE && q < self.pat.len() {
                        q += 1;
                    }
                    if self.pat.get(q) == Some(&SET_CLOSE) {
                        return Ok(q + 1);
                    }
                }
            }
            _ => Ok(q),
        }
    }

    /// The set `[...]` whose `[` is at `p` and `]` at `close`.
    fn in_set(&self, c: u8, p: usize, close: usize) -> bool {
        let (negated, mut i) = if self.pat.get(p + 1) == Some(&NEGATE) { (true, p + 2) } else { (false, p + 1) };
        let mut hit = false;
        while i < close && !hit {
            if self.pat[i] == ESCAPE {
                hit = match_class(c, self.pat[i + 1]);
                i += ESCAPE_LEN;
            } else if i + 2 < close && self.pat[i + 1] == RANGE {
                hit = self.pat[i] <= c && c <= self.pat[i + 2];
                i += 3;
            } else {
                hit = self.pat[i] == c;
                i += 1;
            }
        }
        hit != negated
    }
}

/// Whether `c` is in the class `%cl` (`%a`, `%D`, ...); any other `cl` stands for itself.
fn match_class(c: u8, cl: u8) -> bool {
    let inside = match cl.to_ascii_lowercase() {
        b'a' => c.is_ascii_alphabetic(),
        b'c' => c.is_ascii_control(),
        b'd' => c.is_ascii_digit(),
        b'g' => c.is_ascii_graphic(),
        b'l' => c.is_ascii_lowercase(),
        b'p' => c.is_ascii_punctuation(),
        b's' => c == b' ' || (b'\t'..=b'\r').contains(&c),
        b'u' => c.is_ascii_uppercase(),
        b'w' => c.is_ascii_alphanumeric(),
        b'x' => c.is_ascii_hexdigit(),
        _ => return cl == c,
    };
    if cl.is_ascii_uppercase() { !inside } else { inside }
}

#[cfg(test)]
mod tests;
