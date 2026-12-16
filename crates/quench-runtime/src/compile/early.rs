use aliases::alias_declaration;
mod aliases;
mod annex_b;
pub(super) use annex_b::*;
mod strict;
use super::ast_visit::{self, AstInterests, AstKind, AstMask, AstVisitor, WalkControl};
use oxc_ast::ast::{
    ArrowFunctionExpression, AssignmentExpression, BindingPattern, CallExpression, Expression,
    FormalParameterKind, FormalParameters, Function, Program, SimpleAssignmentTarget, Statement,
    UnaryExpression, UpdateExpression, VariableDeclarationKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;
use std::borrow::Cow;
use strict::validate_strict_statements;

/// Labels preserve the enclosing declaration scope of an Annex B function.
pub(super) fn statement_without_labels<'a, 's>(
    mut statement: &'s Statement<'a>,
) -> &'s Statement<'a> {
    while let Statement::LabeledStatement(labelled) = statement {
        statement = &labelled.body;
    }
    statement
}

pub(super) fn normalize_hashbang(source: &str) -> Cow<'_, str> {
    if !source.starts_with("#!") {
        return Cow::Borrowed(source);
    }
    let end = source
        .find(['\n', '\r', '\u{2028}', '\u{2029}'])
        .unwrap_or(source.len());
    let mut normalized = source.to_owned();
    normalized.replace_range(0..end, &" ".repeat(end));
    Cow::Owned(normalized)
}

/// Eval may inherit new.target from a function, but never its Return grammar.
pub(super) fn class_eval_references_arguments(statements: &[Statement<'_>]) -> bool {
    struct Arguments;
    impl<'a> AstVisitor<'a> for Arguments {
        fn interests(&self) -> AstInterests {
            // Ordinary functions introduce their own arguments binding; arrows inherit it.
            AstInterests::visit(&[AstKind::IdentifierReference]).with_skip(AstMask::FUNCTIONS)
        }

        fn visit_identifier_reference(
            &mut self,
            identifier: &oxc_ast::ast::IdentifierReference<'a>,
        ) -> WalkControl {
            WalkControl::stop_if(identifier.name == ARGUMENTS)
        }
    }
    statements
        .iter()
        .any(|statement| ast_visit::visit_statement(&mut Arguments, statement))
}

pub(super) fn normalize_dynamic_function_body(source: &str) -> Cow<'_, str> {
    if dynamic_body_is_strict(source) || !has_line_leading_html_close(source) {
        return Cow::Borrowed(source);
    }
    let mut normalized = source.as_bytes().to_vec();
    if !neutralize_html_closes(&mut normalized) {
        return Cow::Borrowed(source);
    }
    String::from_utf8(normalized).map_or(Cow::Borrowed(source), Cow::Owned)
}

/// Turns each line-leading `-->` in code into a line comment, returning whether any was.
fn neutralize_html_closes(normalized: &mut [u8]) -> bool {
    let mut lexical = DynamicBodyLexicalState::default();
    let mut line_start = true;
    let mut cursor = 0;
    let mut changed = false;
    while cursor < normalized.len() {
        if line_start
            && lexical.in_code()
            && let Some(comment) = html_close_at(normalized, cursor)
        {
            let end = comment + HTML_CLOSE_MARKER.len();
            normalized[comment..end].copy_from_slice(HTML_CLOSE_REPLACEMENT);
            changed = true;
            cursor = end;
            line_start = false;
            continue;
        }
        let byte = normalized[cursor];
        lexical.advance(normalized, &mut cursor);
        line_start = matches!(byte, b'\n' | b'\r') || line_start && matches!(byte, b' ' | b'\t');
    }
    changed
}

/// The index of a `-->` that `cursor` reaches past its leading blanks, if one is there.
/// The `-->` that opens an HTML close comment, and the `// ` that replaces it in code.
const HTML_CLOSE_MARKER: &[u8] = b"-->";
const HTML_CLOSE_REPLACEMENT: &[u8] = b"// ";

fn html_close_at(bytes: &[u8], cursor: usize) -> Option<usize> {
    let mut comment = cursor;
    while matches!(bytes.get(comment), Some(b' ' | b'\t')) {
        comment += 1;
    }
    (bytes.get(comment..comment.saturating_add(HTML_CLOSE_MARKER.len())) == Some(HTML_CLOSE_MARKER))
        .then_some(comment)
}

/// Whether any `-->` follows only spaces and tabs on its line: the one place an HTML-like
/// closing comment can begin, so a body without such a candidate needs no lexical scan.
fn has_line_leading_html_close(source: &str) -> bool {
    source.match_indices("-->").any(|(start, _)| {
        source.as_bytes()[..start]
            .iter()
            .rev()
            .find(|byte| !matches!(byte, b' ' | b'\t'))
            .is_none_or(|byte| matches!(byte, b'\n' | b'\r'))
    })
}

pub(super) fn normalize_dynamic_function_parameters(source: &str) -> Cow<'_, str> {
    let original = source;
    let source = original.strip_prefix("<!--").unwrap_or(original);
    let mut changed = source.len() != original.len();
    let mut first_line = true;
    let mut lines = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if !first_line && trimmed.starts_with("-->") {
            changed = true;
            lines.push(&line[..line.len() - trimmed.len()]);
        } else {
            lines.push(line);
        }
        first_line = false;
    }
    if changed {
        Cow::Owned(lines.join("\n"))
    } else {
        Cow::Borrowed(source)
    }
}

fn dynamic_body_is_strict(source: &str) -> bool {
    let source = source.trim_start();
    ["'use strict'", "\"use strict\""]
        .iter()
        .any(|directive| source.starts_with(directive))
}

#[derive(Default)]
struct DynamicBodyLexicalState {
    quote: Option<u8>,
    template: bool,
    line_comment: bool,
    block_comment: bool,
    escaped: bool,
}

impl DynamicBodyLexicalState {
    fn in_code(&self) -> bool {
        self.quote.is_none() && !self.template && !self.line_comment && !self.block_comment
    }

    fn advance(&mut self, source: &[u8], cursor: &mut usize) {
        let byte = source[*cursor];
        let next = source.get(*cursor + 1).copied();
        *cursor += 1;
        if self.line_comment {
            self.line_comment = !matches!(byte, b'\n' | b'\r');
        } else if self.block_comment {
            self.close_block_comment(byte, next, cursor);
        } else if self.escaped {
            self.escaped = false;
        } else if byte == b'\\' {
            self.escaped = true;
        } else if let Some(quote) = self.quote {
            if byte == quote || matches!(byte, b'\n' | b'\r') {
                self.quote = None;
            }
        } else if self.template {
            if byte == b'`' {
                self.template = false;
            }
        } else {
            self.open_token(byte, next, cursor);
        }
    }

    fn close_block_comment(&mut self, byte: u8, next: Option<u8>, cursor: &mut usize) {
        if byte == b'*' && next == Some(b'/') {
            self.block_comment = false;
            *cursor += 1;
        }
    }

    /// Opens the comment, string or template that code at `byte` starts, if it starts one.
    fn open_token(&mut self, byte: u8, next: Option<u8>, cursor: &mut usize) {
        match (byte, next) {
            (b'/', Some(b'/')) => {
                self.line_comment = true;
                *cursor += 1;
            }
            (b'/', Some(b'*')) => {
                self.block_comment = true;
                *cursor += 1;
            }
            (b'\'' | b'\"', _) => self.quote = Some(byte),
            (b'`', _) => self.template = true,
            _ => {}
        }
    }
}

mod regexp_modifiers;
pub(super) use regexp_modifiers::*;
mod strict_octal;
pub(super) use strict_octal::*;
mod reach;
pub(super) use reach::*;
mod register_facts;
pub(super) use register_facts::*;
mod fixed_facts;
pub(super) use fixed_facts::*;
mod parameter_checks;
pub(super) use parameter_checks::*;
mod blocks;
use blocks::*;
mod var_names;
pub(super) use var_names::*;
mod function_tree;
pub(super) use function_tree::*;
mod arguments_alias;
pub(super) use arguments_alias::*;

#[cfg(test)]
mod regexp_modifier_tests {
    use super::validate_modifier_groups;

    #[test]
    fn classes_hold_atoms_not_modifier_groups() {
        for pattern in [r"^[(?-i)y]$", r"[a(?-i)]", r"[\](?-i)]", r"(?i:a)[(?-m)]"] {
            assert!(
                validate_modifier_groups(pattern, false).is_ok(),
                "{pattern}"
            );
        }
        assert!(validate_modifier_groups(r"[[a]](?-i)", true).is_err());
        assert!(validate_modifier_groups(r"[a](?-i)", false).is_err());
        assert!(validate_modifier_groups(r"(?ii:a)", false).is_err());
    }
}
