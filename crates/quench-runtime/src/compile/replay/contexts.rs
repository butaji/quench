//! The contexts a function's compilation reads beyond its own syntax, and the call that replays each.
use crate::bytecode::Enclosure;
use super::*;
use crate::bytecode::Enclosure;

/// Where a function declaration or expression is made: everything its compilation reads
/// beyond its own syntax.
#[derive(Clone)]
pub(crate) struct PlainFunctionContext {
    /// A function expression binds its own name inside its body.
    pub(in crate::compile) expression: bool,
    /// `export default function () {}`, which is named `default`.
    pub(in crate::compile) default_export: bool,
    pub(in crate::compile) scopes: super::super::capture_scope::ScopeChain,
    pub(in crate::compile) parent: u32,
    pub(in crate::compile) with_depth: u16,
    pub(in crate::compile) inherited_strict: bool,
    /// A function expression whose `prototype` no program text observes (`call_only`).
    pub(in crate::compile) prototype_unobservable: bool,
}

/// Where an arrow function is made: everything its compilation reads beyond its own syntax,
/// which includes the `this`, `super` and home object of the code around it.
#[derive(Clone)]
pub(crate) struct ArrowContext {
    pub(in crate::compile) scopes: super::super::capture_scope::ScopeChain,
    pub(in crate::compile) parent: Option<u32>,
    pub(in crate::compile) super_static: bool,
    pub(in crate::compile) super_home: bool,
    pub(in crate::compile) super_home_atom: Option<Atom>,
    pub(in crate::compile) inherited_strict: bool,
    pub(in crate::compile) enclosure: Enclosure,
    pub(in crate::compile) lexical_this_atom: Option<Atom>,
    pub(in crate::compile) super_call_binds_this: bool,
    pub(in crate::compile) with_depth: u16,
}

/// Where an object literal's method is made: its property's span, the home object `super`
/// reads, and the scopes and strictness around it.
#[derive(Clone)]
pub(crate) struct ObjectMethodContext {
    pub(in crate::compile) property_span: oxc_span::Span,
    pub(in crate::compile) home_atom: Atom,
    pub(in crate::compile) scopes: super::super::capture_scope::ScopeChain,
    pub(in crate::compile) parent: u32,
    pub(in crate::compile) with_depth: u16,
    pub(in crate::compile) inherited_strict: bool,
}

/// Where a class's method, getter or setter (not its constructor) is made: the class
/// element's span, which includes `static`, and the home object of its class side.
#[derive(Clone)]
pub(crate) struct ClassMethodContext {
    pub(in crate::compile) element_span: oxc_span::Span,
    pub(in crate::compile) home_atom: Atom,
    pub(in crate::compile) scopes: super::super::capture_scope::ScopeChain,
    pub(in crate::compile) parent: Option<u32>,
    pub(in crate::compile) with_depth: u16,
}

/// How a replayable function was compiled at load.
#[derive(Clone)]
pub(crate) enum ReplayCall {
    Plain(PlainFunctionContext),
    Arrow(ArrowContext),
    ObjectMethod(ObjectMethodContext),
    ClassMethod(ClassMethodContext),
}

impl ReplayCall {
    /// The source the function is parsed from again: its own text, or, for a class method,
    /// its class element's, which also says whether it is static.
    pub(super) fn source_span(
        &self,
        function: Option<crate::bytecode::SourceSpan>,
    ) -> Option<(u32, u32)> {
        match self {
            Self::ClassMethod(context) => {
                Some((context.element_span.start, context.element_span.end))
            }
            Self::ObjectMethod(context) => {
                Some((context.property_span.start, context.property_span.end))
            }
            Self::Plain(_) | Self::Arrow(_) => function.map(|span| (span.start, span.end)),
        }
    }
}
