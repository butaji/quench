//! The compiled options of a first-call stub.
use super::*;

/// The options of a first-call stub: its source, a rest parameter for its arguments, and its strictness.
pub(super) fn first_call_options<'a>(
    source_span: Option<crate::bytecode::SourceSpan>,
    strict: bool,
) -> FunctionOptions<'a> {
    FunctionOptions {
        source_span,
        rest_override: true,
        implicit_body: Some(ImplicitBody::FirstCallStub),
        kind: FunctionKind::Ordinary(Body::Plain),
        strictness: Strictness::of(strict),
        ..FunctionOptions::default()
    }
}
