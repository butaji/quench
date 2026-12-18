use super::super::admit::admit;
use crate::bytecode::DeclaredTypes;
use crate::compile::ast_visit::{
    WalkControl,
    mut_visit::{AstMutVisitor, MutKind, MutMask, visit_program},
};
use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::{SourceType, Span};

/// Erases every span, so that trees compare by their shape alone.
struct Unspan;

impl<'a> AstMutVisitor<'a> for Unspan {
    fn mask(&self) -> MutMask {
        MutMask::of(&[MutKind::Span])
    }

    fn visit_span(&mut self, span: &mut Span) -> WalkControl {
        *span = Span::empty(0);
        WalkControl::Continue
    }
}

/// Lowering `typed` admits to the statements `javascript` parses to, span for span.
fn assert_lowers_to(typed: &str, javascript: &str) {
    let allocator = Allocator::default();
    let mut lowered = Parser::new(&allocator, typed, SourceType::ts())
        .parse()
        .program;
    admit(&allocator, &mut lowered, &mut DeclaredTypes::default());
    let mut expected = Parser::new(&allocator, javascript, SourceType::mjs())
        .parse()
        .program;
    let mut unspan = Unspan;
    visit_program(&mut unspan, &mut lowered);
    visit_program(&mut unspan, &mut expected);
    assert_eq!(
        format!("{:?}", lowered.body),
        format!("{:?}", expected.body)
    );
}

#[test]
fn namespaces_lower_to_the_statements_tsc_emits() {
    assert_lowers_to(
        "namespace A.B { export const k = 1; export function f() { return k; } const hidden = 2; }",
        "var A; A || (A = {}); { let B = A.B || (A.B = {}); { const k = 1; B.k = k; function f() { return k; } B.f = f; const hidden = 2; } }",
    );
    assert_lowers_to(
        "namespace O { export namespace I { export const x = 1; } }",
        "var O; O || (O = {}); { let I; I = O.I || (O.I = {}); { const x = 1; I.x = x; } }",
    );
}

#[test]
fn exported_namespaces_publish_from_the_module_binding() {
    assert_lowers_to(
        "export namespace M { export let z = 0; }",
        "export var M; M || (M = {}); { let z = 0; M.z = z; }",
    );
}
