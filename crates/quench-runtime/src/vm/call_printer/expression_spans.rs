//! The source expression each frozen call site names, read from its line's tokens (`freeze_expressions`): the simple member
//! prefix before the call position, cut at the argument list's close.
use super::CallSites;
use crate::bytecode::{CallSiteDescription, SourceSpan};
use oxc_parser::{Kind, Token};
use std::iter::Peekable;

/// Node 26's `getFirstExpression`: remember a simple member prefix before the
/// call position, then stop at the first balanced argument list on that line.
/// OXC owns tokenization; line prefixes and closing pairs are processed once,
/// even when thousands of calls share a minified line.
pub(super) fn freeze_expressions(source: &str, tokens: &[Token], sites: &mut CallSites) {
    let starts: Vec<_> = crate::bytecode::source_line_starts(source).collect();
    let mut sites = sites.values_mut().peekable();
    let mut scan = LineScan::default();
    while let Some(site) = sites.peek() {
        let line = starts
            .partition_point(|start| *start <= site.offset as usize)
            .checked_sub(1)
            .expect("source begins at zero");
        let start = starts[line];
        let next = starts.get(line + 1).copied();
        let text = source[start..next.unwrap_or(source.len())]
            .trim_end_matches(['\r', '\n', '\u{2028}', '\u{2029}']);
        let end = start + text.len();
        let first = tokens.partition_point(|token| (token.start() as usize) < start);
        let last = tokens.partition_point(|token| (token.start() as usize) < end);
        let line_tokens = &tokens[first..last];
        scan.index(line_tokens);
        freeze_line_sites(
            &mut sites,
            next.unwrap_or(source.len() + 1),
            line_tokens,
            &scan,
            end as u32,
        );
    }
}

/// Freezes the expression of each call site before `bound` in `sites`, whose line's tokens are `tokens` and ends at `end`.
fn freeze_line_sites<'a>(
    sites: &mut Peekable<impl Iterator<Item = &'a mut CallSiteDescription>>,
    bound: usize,
    tokens: &[Token],
    scan: &LineScan,
    end: u32,
) {
    let mut prefix = MemberPrefix::default();
    while sites
        .peek()
        .is_some_and(|site| (site.offset as usize) < bound)
    {
        let site = sites.next().expect("line has a site");
        prefix.advance(tokens, site.offset);
        let cursor = prefix.cursor;
        let finish = scan.endings[cursor].unwrap_or(end).min(end);
        // Node's semicolon terminator converts its token object to zero;
        // that yields no source expression, rather than the following statement.
        site.expression = if scan.semicolons[cursor].is_some_and(|semicolon| semicolon < finish) {
            None
        } else {
            let begin = prefix.member_start.unwrap_or(site.offset);
            (begin < finish).then_some(SourceSpan {
                start: begin,
                end: finish,
            })
        };
    }
}

/// A source line's token facts: each `(` token's close, and from each token on, the end of its argument list and the
/// next `;`.
#[derive(Default)]
struct LineScan {
    /// The open parentheses not yet closed.
    pending: Vec<usize>,
    closes: Vec<Option<u32>>,
    endings: Vec<Option<u32>>,
    semicolons: Vec<Option<u32>>,
}

impl LineScan {
    /// Indexes the tokens of one line, reusing the buffers of the lines before it.
    fn index(&mut self, tokens: &[Token]) {
        self.close_parens(tokens);
        self.index_endings(tokens);
    }

    fn close_parens(&mut self, tokens: &[Token]) {
        self.closes.clear();
        self.closes.resize(tokens.len(), None);
        self.pending.clear();
        for (index, token) in tokens.iter().enumerate() {
            match token.kind() {
                Kind::LParen => self.pending.push(index),
                Kind::RParen => {
                    if let Some(open) = self.pending.pop() {
                        self.closes[open] = Some(token.end());
                    }
                }
                _ => {}
            }
        }
    }

    fn index_endings(&mut self, tokens: &[Token]) {
        self.endings.clear();
        self.endings.resize(tokens.len() + 1, None);
        self.semicolons.clear();
        self.semicolons.resize(tokens.len() + 1, None);
        for index in (0..tokens.len()).rev() {
            self.endings[index] = if tokens[index].kind() == Kind::LParen {
                self.closes[index]
            } else {
                self.endings[index + 1]
            };
            self.semicolons[index] = if tokens[index].kind() == Kind::Semicolon {
                Some(tokens[index].start())
            } else {
                self.semicolons[index + 1]
            };
        }
    }
}

/// The scan of one line's tokens for the simple member expression before a call position.
#[derive(Default)]
struct MemberPrefix {
    /// The count of tokens read so far.
    cursor: usize,
    /// The start of the token before the current one, when it names an expression.
    previous_name: Option<u32>,
    /// The start of the simple member expression the next call's expression begins at.
    member_start: Option<u32>,
}

impl MemberPrefix {
    /// Reads the tokens that start before `offset`.
    fn advance(&mut self, tokens: &[Token], offset: u32) {
        while self.cursor < tokens.len() && tokens[self.cursor].start() < offset {
            let token = tokens[self.cursor];
            let kind = token.kind();
            self.cursor += 1;
            if kind == Kind::Semicolon {
                self.member_start = None;
                continue;
            }
            if member_access(kind) && self.previous_name.is_some() {
                self.member_start = self.member_start.or(self.previous_name);
            } else if ends_member_prefix(kind) {
                self.member_start = None;
            }
            self.previous_name = expression_name(kind).then_some(token.start());
        }
    }
}

/// Acorn's `name` label includes contextual keywords, `await`, `yield` and `enum`.
fn expression_name(kind: Kind) -> bool {
    kind.is_identifier() || matches!(kind, Kind::Await | Kind::Yield | Kind::Enum)
}

fn member_access(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Dot | Kind::QuestionDot | Kind::LBrack | Kind::RBrack
    )
}

/// A token that is neither a member access, a name, a string or a number ends a simple member prefix.
fn ends_member_prefix(kind: Kind) -> bool {
    !member_access(kind) && !expression_name(kind) && kind != Kind::Str && !kind.is_number()
}
