//! Glob patterns (`path.matchesGlob`, `fs.glob`, `fs.watch`'s `ignore`), parsed once into
//! tokens: matched here by hand, so matching links no regex engine, and rendered as a RegExp
//! source where JavaScript matches them. Matching follows minimatch where Node does: a leading
//! `!` or `^` negates a class, and a wildcard never matches a segment's leading `.`.

use quench_runtime::bitset::BitSet;

#[derive(Clone, PartialEq)]
enum Token {
    Literal(char),
    /// `*`: `[^/]*`.
    Run,
    /// `**/` at a segment's start: `(?:[^/]+/)*`.
    Segments,
    /// Any other `**`: `.*`, which stops at a line feed.
    Any,
    /// `?`: `[^/]`.
    One,
    /// `[...]`, its members as written; a leading `!` or `^` negates, as in minimatch.
    Class {
        negated: bool,
        members: Vec<char>,
    },
}

pub(crate) struct Glob(Vec<Token>);

/// A class member set as a RegExp class reads it: single characters and `a-z` ranges.
struct Members(Vec<(char, char)>);

/// The offset of a `**/` run's `/` from its first `*`.
const GLOBSTAR_SLASH_OFFSET: usize = 2;
/// The members of a class operator pair such as `&&`, `--` or `~~`.
const PAIR_WIDTH: usize = 2;
/// The members of a `low-high` class range.
const RANGE_WIDTH: usize = 3;

impl Glob {
    pub(crate) fn new(pattern: &str) -> Self {
        let chars: Vec<char> = pattern.chars().collect();
        let mut tokens = Vec::new();
        let mut index = 0;
        while index < chars.len() {
            match chars[index] {
                '*' if chars.get(index + 1) == Some(&'*') => {
                    let segment_start = index == 0 || chars[index - 1] == '/';
                    if segment_start && chars.get(index + GLOBSTAR_SLASH_OFFSET) == Some(&'/') {
                        tokens.push(Token::Segments);
                        index += GLOBSTAR_SLASH_OFFSET;
                    } else {
                        tokens.push(Token::Any);
                        index += 1;
                    }
                }
                '*' => tokens.push(Token::Run),
                '?' => tokens.push(Token::One),
                '[' => match chars[index + 1..].iter().position(|ch| *ch == ']') {
                    Some(end) => {
                        let end = index + 1 + end;
                        let negated = matches!(chars.get(index + 1), Some('!' | '^'));
                        let start = index + 1 + usize::from(negated);
                        tokens.push(Token::Class {
                            negated,
                            members: chars[start..end].to_vec(),
                        });
                        index = end;
                    }
                    None => tokens.push(Token::Literal('[')),
                },
                ch => tokens.push(Token::Literal(ch)),
            }
            index += 1;
        }
        Self(tokens)
    }

    /// The pattern as an anchored RegExp source.
    pub(crate) fn regex_source(&self) -> String {
        let mut source = String::from("^");
        for token in &self.0 {
            match token {
                Token::Literal(ch) => push_literal(&mut source, *ch),
                Token::Run => source.push_str("[^/]*"),
                Token::Segments => source.push_str("(?:[^/]+/)*"),
                Token::Any => source.push_str(".*"),
                Token::One => source.push_str("[^/]"),
                Token::Class { negated, members } => push_class(&mut source, *negated, members),
            }
        }
        source.push('$');
        source
    }

    /// Whether `text` matches the whole pattern; `None` for a class a RegExp rejects.
    pub(crate) fn matches(&self, text: &str) -> Option<bool> {
        let classes = self
            .0
            .iter()
            .map(|token| match token {
                Token::Class { members, .. } => Members::new(members).map(Some),
                Token::Literal(..)
                | Token::Run
                | Token::Segments
                | Token::Any
                | Token::One => Some(None),
            })
            .collect::<Option<Vec<_>>>()?;
        let text: Vec<char> = text.chars().collect();
        // One bit per (token, position) state: set when that state is known not to match.
        let mut failed = BitSet::new((self.0.len() + 1) * (text.len() + 1));
        Some(self.match_from(&classes, &text, 0, 0, &mut failed))
    }

    /// Whether the pattern from `token` matches the text from `at`; a failing state is
    /// remembered in `failed`.
    fn match_from(
        &self,
        classes: &[Option<Members>],
        text: &[char],
        token: usize,
        at: usize,
        failed: &mut BitSet,
    ) -> bool {
        let state = token * (text.len() + 1) + at;
        if failed.contains(state) {
            return false;
        }
        let matched = self.match_token(classes, text, token, at, failed);
        if !matched {
            failed.insert(state);
        }
        matched
    }

    /// The pattern's end, a wildcard span, or one character.
    fn match_token(
        &self,
        classes: &[Option<Members>],
        text: &[char],
        token: usize,
        at: usize,
        failed: &mut BitSet,
    ) -> bool {
        match self.0.get(token) {
            None => at == text.len(),
            Some(Token::Run) => self.match_span(classes, text, token, at, failed, '/'),
            Some(Token::Any) => self.match_span(classes, text, token, at, failed, '\n'),
            Some(Token::Segments) => self.match_segments(classes, text, token, at, failed),
            Some(_) => self.match_character(classes, text, token, at, failed),
        }
    }

    /// A wildcard span: it consumes up to a `stop` character or a hidden segment, and the
    /// rest of the pattern tries each length, longest first.
    fn match_span(
        &self,
        classes: &[Option<Members>],
        text: &[char],
        token: usize,
        at: usize,
        failed: &mut BitSet,
        stop: char,
    ) -> bool {
        let run = (at..text.len())
            .position(|index| text[index] == stop || hidden(text, index))
            .unwrap_or(text.len() - at);
        (0..=run)
            .rev()
            .any(|length| self.match_from(classes, text, token + 1, at + length, failed))
    }

    /// `**/` at a segment's start: whole segments, or none.
    fn match_segments(
        &self,
        classes: &[Option<Members>],
        text: &[char],
        token: usize,
        at: usize,
        failed: &mut BitSet,
    ) -> bool {
        let segment = text[at..]
            .iter()
            .position(|ch| *ch == '/')
            .filter(|length| *length > 0 && !hidden(text, at));
        segment.is_some_and(|length| self.match_from(classes, text, token, at + length + 1, failed))
            || self.match_from(classes, text, token + 1, at, failed)
    }

    /// One character: a literal, `?` or a class, then the rest of the pattern.
    fn match_character(
        &self,
        classes: &[Option<Members>],
        text: &[char],
        token: usize,
        at: usize,
        failed: &mut BitSet,
    ) -> bool {
        self.accepts(classes, text, token, at)
            && self.match_from(classes, text, token + 1, at + 1, failed)
    }

    /// Whether the one-character token at `token` accepts the character at `at`.
    fn accepts(&self, classes: &[Option<Members>], text: &[char], token: usize, at: usize) -> bool {
        let next = text.get(at).copied();
        // As in minimatch, a wildcard never matches a segment's leading `.`.
        let wild = next.filter(|_| !hidden(text, at));
        match &self.0[token] {
            Token::Literal(ch) => next == Some(*ch),
            Token::One => wild.is_some_and(|ch| ch != '/'),
            Token::Class { negated, .. } => wild
                .zip(classes[token].as_ref())
                .is_some_and(|(ch, members)| members.contains(ch) != *negated),
            Token::Run | Token::Any | Token::Segments => false,
        }
    }
}

/// Whether the character at `index` is a segment's leading `.`.
fn hidden(text: &[char], index: usize) -> bool {
    text[index] == '.' && (index == 0 || text[index - 1] == '/')
}

/// A literal character, escaped where a RegExp would read it as syntax.
fn push_literal(source: &mut String, ch: char) {
    if ".+()|{}^$\\[".contains(ch) {
        source.push('\\');
    }
    source.push(ch);
}

/// A class as a RegExp class: its members as written, with backslashes escaped.
fn push_class(source: &mut String, negated: bool, members: &[char]) {
    source.push('[');
    if negated {
        source.push('^');
    }
    for &ch in members {
        if ch == '\\' {
            source.push_str("\\\\");
        } else {
            source.push(ch);
        }
    }
    source.push(']');
}

impl Members {
    /// The members of `[members]`, or `None` where a RegExp class rejects them: an empty
    /// class, a nested class, a set operation, or a range running backwards.
    fn new(members: &[char]) -> Option<Self> {
        let operation = members
            .windows(PAIR_WIDTH)
            .any(|pair| pair[0] == pair[1] && matches!(pair[0], '&' | '-' | '~'));
        if members.is_empty() || members.contains(&'[') || operation {
            return None;
        }
        let mut ranges = Vec::new();
        let mut index = 0;
        while index < members.len() {
            let low = members[index];
            if members.get(index + 1) == Some(&'-') && index + RANGE_WIDTH <= members.len() {
                let high = members[index + RANGE_WIDTH - 1];
                if high < low {
                    return None;
                }
                ranges.push((low, high));
                index += RANGE_WIDTH;
            } else {
                ranges.push((low, low));
                index += 1;
            }
        }
        Some(Self(ranges))
    }

    fn contains(&self, ch: char) -> bool {
        self.0
            .iter()
            .any(|(low, high)| (*low..=*high).contains(&ch))
    }
}
