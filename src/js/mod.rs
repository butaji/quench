//! JavaScript front end: parses and checks early errors using `oxc_parser` + `oxc_semantic`, then
//! lowers the AST directly into QuenchCode `Blocks` (the tree `qx jstree` hands the kernel).

use std::borrow::Cow;

use oxc_allocator::Allocator;
use oxc_ast::ast::Expression as AstExpression;
use oxc_parser::{ParseOptions, Parser};
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;

use crate::block::{Blocks, Ref};

mod lower;
mod lower_expr;
mod wtf8;
use lower::Lower;

fn node(b: &mut Blocks, tag: &str, kids: &[Ref]) -> Ref {
    let mut items = Vec::with_capacity(kids.len() + 1);
    items.push(b.string(tag.as_bytes()));
    items.extend_from_slice(kids);
    b.node_of(&items)
}

pub fn parse(b: &mut Blocks, src: &str, filename: &str) -> Result<Ref, String> {
    parse_with_mode(b, src, filename, false)
}

fn fmt_diags<E: std::fmt::Display>(filename: &str, diags: &[E]) -> String {
    diags.iter().map(|e| format!("{filename}: {e}")).collect::<Vec<_>>().join("\n")
}

/// Parses and lowers `src`. The parser's checks and the lowering recurse once per nested
/// expression, so a long chain (a minified bundle's `a + b + ...`) overflows the 8 MB main stack:
/// the work runs on a `BIG_STACK` thread.
pub fn parse_with_mode(b: &mut Blocks, src: &str, filename: &str, is_module: bool) -> Result<Ref, String> {
    parse_with_mode_base(b, src, filename, is_module, None)
}

fn parse_with_mode_base(b: &mut Blocks, src: &str, filename: &str, is_module: bool, surrogate_base: Option<u32>) -> Result<Ref, String> {
    std::thread::scope(|s| {
        crate::big_stack()
            .spawn_scoped(s, || parse_on_big_stack_base(b, src, filename, is_module, surrogate_base))
            .expect("spawn parse thread")
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// True when an expression is a call expression, possibly wrapped in parentheses.
fn is_call_target_expr(e: &AstExpression<'_>) -> bool {
    match e {
        AstExpression::ParenthesizedExpression(p) => is_call_target_expr(&p.expression),
        AstExpression::CallExpression(_) => true,
        _ => false,
    }
}

fn snippet_is_call_expr(s: &str) -> bool {
    let allocator = Allocator::default();
    match Parser::new(&allocator, s, SourceType::script()).parse_expression() {
        Ok(e) => is_call_target_expr(&e),
        Err(_) => false,
    }
}

/// Annex B allows `let` as a label in sloppy code. OXC lexes an unescaped `let`
/// as a reserved word before checking for `:`, so spell such labels with the
/// equivalent escape; OXC then decodes the label name back to `let` and still
/// rejects it in strict code.
fn rewrite_let_labels(src: &str) -> Cow<'_, str> {
    if !src.contains("let") { return Cow::Borrowed(src); }
    let b = src.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0usize;
    let mut prev_word: Option<&[u8]> = None;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < b.len() && b[i] != b'\n' && b[i] != b'\r' { i += 1; }
            out.extend_from_slice(&b[start..i]);
            continue;
        }
        if c == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; }
            i = (i + 2).min(b.len());
            out.extend_from_slice(&b[start..i]);
            continue;
        }
        if c == b'\'' || c == b'"' || c == b'`' {
            let q = c;
            let start = i;
            i += 1;
            while i < b.len() {
                if b[i] == b'\\' { i = (i + 2).min(b.len()); continue; }
                if b[i] == q { i += 1; break; }
                i += 1;
            }
            out.extend_from_slice(&b[start..i]);
            prev_word = None;
            continue;
        }
        let is_ident_char = |x: u8| x.is_ascii_alphanumeric() || x == b'_' || x == b'$' || x >= 0x80;
        if is_ident_char(c) {
            let start = i;
            while i < b.len() && is_ident_char(b[i]) { i += 1; }
            let word = &b[start..i];
            if word == b"let" {
                let mut j = i;
                while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r' | b'\n' | b'\x0b' | b'\x0c') { j += 1; }
                while j + 1 < b.len() && b[j] == b'/' && b[j + 1] == b'*' {
                    j += 2;
                    while j + 1 < b.len() && !(b[j] == b'*' && b[j + 1] == b'/') { j += 1; }
                    j = (j + 2).min(b.len());
                    while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r' | b'\n' | b'\x0b' | b'\x0c') { j += 1; }
                }
                let label_here = j < b.len() && b[j] == b':';
                let after_break = matches!(prev_word, Some(w) if w == b"break" || w == b"continue");
                if label_here || after_break {
                    out.extend_from_slice(b"l\\u0065t");
                } else {
                    out.extend_from_slice(word);
                }
            } else {
                out.extend_from_slice(word);
            }
            prev_word = Some(word);
            continue;
        }
        if !matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'\x0b' | b'\x0c') {
            prev_word = None;
        }
        out.push(c);
        i += 1;
    }
    if out == b { Cow::Borrowed(src) } else { Cow::Owned(String::from_utf8(out).unwrap_or_else(|_| src.to_string())) }
}
fn parse_on_big_stack_base(b: &mut Blocks, src: &str, filename: &str, is_module: bool, surrogate_base: Option<u32>) -> Result<Ref, String> {
    let mut owned: Option<String> = match rewrite_let_labels(src) {
        Cow::Borrowed(_) => None,
        Cow::Owned(s) => Some(s),
    };
    let source_type = if is_module { SourceType::mjs() } else { SourceType::script() };
    let opts = ParseOptions { parse_regular_expression: true, ..ParseOptions::default() };
    let mut tries = 0usize;
    loop {
        let text: &str = owned.as_deref().unwrap_or(src);
        let allocator = Allocator::default();
        let ret = Parser::new(&allocator, text, source_type).with_options(opts).parse();
        let bad = ret.diagnostics.iter().find_map(|d| {
            if !d.message.contains("Cannot assign to this expression") { return None; }
            let label = d.labels.first()?;
            let span = label.span();
            let (s, e) = (span.start as usize, span.end as usize);
            if s >= e || e > text.len() || !text.is_char_boundary(s) || !text.is_char_boundary(e) { return None; }
            if snippet_is_call_expr(&text[s..e]) { Some((s, e)) } else { None }
        });
        if let Some((s, e)) = bad && tries < 256 {
            let call = text[s..e].to_string();
            let mut next = String::with_capacity(text.len() + call.len() + 24);
            next.push_str(&text[..s]);
            next.push_str("__qc_webcompat_lhs__[");
            next.push_str(&call);
            next.push(']');
            next.push_str(&text[e..]);
            drop(ret);
            owned = Some(next);
            tries += 1;
            continue;
        }
        if !ret.diagnostics.is_empty() {
            return Err(fmt_diags(filename, &ret.diagnostics));
        }
        let sem = SemanticBuilder::new().with_check_syntax_error(true).build(&ret.program);
        if !sem.diagnostics.is_empty() {
            return Err(fmt_diags(filename, &sem.diagnostics));
        }
        let strict = is_module || ret.program.directives.iter().any(|d| d.directive == "use strict");
        let mut lower = Lower { b, src: text, strict, surrogate_base };
        let stmts = lower.stmts_with_directives(&ret.program.directives, &ret.program.body)?;
        return Ok(lower.node("Script", &[stmts]));
    }
}
