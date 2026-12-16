//! Declared function signatures, local bindings and parameter shapes: what a TypeScript annotation
//! says a function returns, takes as its rest parameter or as `this`, what each annotated local
//! holds, and what each parameter's or local's object type (a literal, or an interface or alias the
//! program declares) and each parameter's top-level class type declares
//! (`DeclaredTypes::signatures`, `DeclaredTypes::locals`, `DeclaredTypes::members`,
//! `DeclaredTypes::local_members`,
//! `DeclaredTypes::parameter_classes`, `DeclaredTypes::parameters`). A declaration is a seed, not
//! a proof (TypeScript is unsound), so a tier checks it once where a value enters and trusts it.

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;

use super::{
    DECLARED_ANY, Named, TypeNames, declared_language, declared_language_in, element_languages,
};
use crate::bytecode::{DeclaredSignature, DeclaredTypes};
use crate::compile::ast_visit::{self, AstInterests, AstKind, AstVisitor, WalkControl};
use crate::compile::class::class_method_source_span;
use crate::typed_ir::language_bit;

use crate::bytecode::TOP_LEVEL;

/// Record each declared signature and annotated local of `program`, keyed by the source span
/// start each function's bytecode header begins at. Run before admission, so the annotations
/// are still in place.
pub(super) fn collect<'a>(
    program: &Program<'a>,
    names: &TypeNames<'_>,
    declarations: &mut DeclaredTypes,
) {
    let mut collect = Collect {
        text: program.source_text,
        declarations,
        function: Some(TOP_LEVEL),
        class: TOP_LEVEL,
        method: None,
        loop_head: false,
        names,
    };
    ast_visit::visit_program(&mut collect, program);
}

struct Collect<'a, 'd> {
    text: &'a str,
    declarations: &'d mut DeclaredTypes,
    /// The innermost enclosing function's key; `None` where that function's bytecode has no
    /// source span, so its locals have no key to attach to.
    function: Option<u32>,
    /// The enclosing class's span start: a constructor's header begins there.
    class: u32,
    /// The method whose value is visited next: its value's span and its key (`None` where the
    /// method has no source span).
    method: Option<(Span, Option<u32>)>,
    /// Whether the visit is inside a `for`-`in`/`of` head, whose bindings take no annotation.
    loop_head: bool,
    /// The program's type-level names, which a parameter annotation may name a class by.
    names: &'d TypeNames<'d>,
}

impl<'a> AstVisitor<'a> for Collect<'a, '_> {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[
            AstKind::Class,
            AstKind::MethodDefinition,
            AstKind::Function,
            AstKind::ArrowFunctionExpression,
            AstKind::VariableDeclarator,
            AstKind::CatchParameter,
            AstKind::ForOfStatement,
            AstKind::ForInStatement,
        ])
    }

    fn visit_class(&mut self, class: &Class<'a>) -> WalkControl {
        let outer = std::mem::replace(&mut self.class, class.span.start);
        ast_visit::walk_class(self, class);
        self.class = outer;
        WalkControl::Skip
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) -> WalkControl {
        let key = if method.kind.is_constructor() {
            Some(self.class)
        } else {
            class_method_source_span(self.text, method.span, method.key.span().start)
                .map(|span| span.start)
        };
        let outer = self.method.replace((method.value.span, key));
        ast_visit::walk_method_definition(self, method);
        self.method = outer;
        WalkControl::Skip
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) -> WalkControl {
        let key = match self.method {
            Some((span, key)) if span == function.span => key,
            _ => Some(function.span.start),
        };
        if let Some(start) = key {
            let returns = returns_of(
                function.r#async || function.generator,
                function.return_type.as_deref(),
                self.names,
            );
            let this = this_of(function.this_param.as_deref(), self.names);
            self.record(start, returns, &function.params, this);
        }
        let outer = std::mem::replace(&mut self.function, key);
        ast_visit::walk_function(self, function, flags);
        self.function = outer;
        WalkControl::Skip
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) -> WalkControl {
        let start = arrow.span.start;
        let returns = returns_of(arrow.r#async, arrow.return_type.as_deref(), self.names);
        self.record(start, returns, &arrow.params, DECLARED_ANY);
        let outer = self.function.replace(start);
        ast_visit::walk_arrow_function_expression(self, arrow);
        self.function = outer;
        WalkControl::Skip
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) -> WalkControl {
        if !self.loop_head {
            let name = declarator
                .id
                .get_identifier_name()
                .map(|name| name.as_str());
            // An unannotated `const x = e as T` (or `<T>e`) is typed as if written `const x: T = e`.
            // `satisfies` keeps the expression's own type, and `x!` names no type: neither is recorded.
            let ty = match (&declarator.type_annotation, &declarator.init) {
                (Some(annotation), _) => Some(&annotation.type_annotation),
                (None, Some(init)) => asserted_type(init),
                (None, None) => None,
            };
            self.local(name, ty);
        }
        WalkControl::Continue
    }

    fn visit_catch_parameter(&mut self, parameter: &CatchParameter<'a>) -> WalkControl {
        self.local(
            parameter
                .pattern
                .get_identifier_name()
                .map(|name| name.as_str()),
            parameter
                .type_annotation
                .as_deref()
                .map(|annotation| &annotation.type_annotation),
        );
        WalkControl::Continue
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) -> WalkControl {
        self.visit_loop_head(&statement.left);
        ast_visit::visit_expression(self, &statement.right);
        ast_visit::visit_statement(self, &statement.body);
        WalkControl::Skip
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) -> WalkControl {
        self.visit_loop_head(&statement.left);
        ast_visit::visit_expression(self, &statement.right);
        ast_visit::visit_statement(self, &statement.body);
        WalkControl::Skip
    }
}

impl<'a> Collect<'a, '_> {
    /// Visit a `for`-`in`/`of` head's binding without recording its annotation.
    fn visit_loop_head(&mut self, left: &ForStatementLeft<'a>) {
        self.loop_head = true;
        ast_visit::visit_for_statement_left(self, left);
        self.loop_head = false;
    }

    /// Record a signature unless every part is `DECLARED_ANY`, and each parameter's declared shape.
    fn record(&mut self, start: u32, returns: u16, params: &FormalParameters<'_>, this: u16) {
        let rest = rest_of(params, self.names);
        if returns != DECLARED_ANY || rest != DECLARED_ANY || this != DECLARED_ANY {
            self.declarations.declare_signature(DeclaredSignature {
                start,
                returns,
                rest,
                this,
            });
        }
        self.parameters(start, params);
    }

    /// Record the declared shape of each parameter with a plain identifier pattern and a type
    /// annotation: the properties of an object type (a type literal, or an interface or alias the
    /// program declares), or the top-level class a type reference names.
    fn parameters(&mut self, function: u32, params: &FormalParameters<'_>) {
        for (index, parameter) in params.items.iter().enumerate() {
            let (Ok(index), Some(annotation)) = (u16::try_from(index), &parameter.type_annotation)
            else {
                continue;
            };
            if parameter.pattern.get_identifier_name().is_none() {
                continue;
            }
            self.parameter_languages(function, index, parameter, annotation);
            if let TSType::TSTypeReference(reference) = &annotation.type_annotation
                && let TSTypeName::IdentifierReference(name) = &reference.type_name
                && let Some(
                    Named::Class(class)
                    | Named::Resolved {
                        class: Some(class), ..
                    },
                ) = self.names.get(name.name.as_str())
            {
                self.declarations
                    .declare_parameter_class(function, index, class);
            }
            for (member, languages) in self.object_members(&annotation.type_annotation) {
                self.declarations
                    .declare_member(function, index, &member, languages);
            }
        }
    }

    /// The declared properties an object-shaped annotation names, each with a closed language set
    /// (`DECLARED_ANY` members are left out). An optional property admits `undefined`, as an optional
    /// class field does.
    fn object_members(&self, ty: &TSType<'_>) -> Vec<(Box<str>, u16)> {
        let members = self.names.members_of(ty).unwrap_or_default();
        members
            .into_iter()
            .filter(|(_, languages)| *languages != DECLARED_ANY)
            .collect()
    }

    /// Record a parameter's language set when the program's type names resolve it to a different set
    /// than the name-free reading (`declared_language`). An optional or defaulted parameter admits
    /// `undefined`, as its declared set does (`compile::typescript::declared_parameters`).
    fn parameter_languages(
        &mut self,
        function: u32,
        index: u16,
        parameter: &FormalParameter<'_>,
        annotation: &TSTypeAnnotation<'_>,
    ) {
        let named = declared_language_in(&annotation.type_annotation, self.names);
        if named == declared_language(&annotation.type_annotation) {
            return;
        }
        let languages =
            if named != DECLARED_ANY && (parameter.optional || parameter.initializer.is_some()) {
                named | language_bit(crate::ValueType::Undefined)
            } else {
                named
            };
        self.declarations
            .declare_parameter(function, index, languages);
    }

    /// Record a local binding of a plain identifier with a declared type (an annotation, or an
    /// assertion initializer's type), in the innermost function.
    /// An array annotation is recorded for its element types even where its own languages are open.
    /// An object-shaped annotation (a literal, or an interface or alias the program declares) also
    /// records its properties for the local (`DeclaredTypes::declare_local_member`).
    fn local(&mut self, name: Option<&str>, ty: Option<&TSType<'_>>) {
        let (Some(function), Some(name), Some(ty)) = (self.function, name, ty) else {
            return;
        };
        let languages = declared_language_in(ty, self.names);
        let elements = element_languages(ty, self.names);
        if languages != DECLARED_ANY || elements != DECLARED_ANY {
            self.declarations
                .declare_local(function, name, languages, elements);
        }
        for (member, languages) in self.object_members(ty) {
            self.declarations
                .declare_local_member(function, name, &member, languages);
        }
    }
}

/// The type an initializer asserts, for a local without an annotation: `e as T` and `<T>e`, through
/// parentheses. `as const` names no type, and `satisfies` and `e!` keep the operand's own type, so
/// they assert nothing here.
fn asserted_type<'b, 'a>(init: &'b Expression<'a>) -> Option<&'b TSType<'a>> {
    match init {
        Expression::ParenthesizedExpression(inner) => asserted_type(&inner.expression),
        Expression::TSAsExpression(value) if !is_const_assertion(&value.type_annotation) => {
            Some(&value.type_annotation)
        }
        Expression::TSTypeAssertion(value) => Some(&value.type_annotation),
        _ => None,
    }
}

/// Whether `ty` is the `const` of an `as const` assertion (a type reference named `const`).
fn is_const_assertion(ty: &TSType<'_>) -> bool {
    matches!(ty, TSType::TSTypeReference(reference)
        if matches!(&reference.type_name, TSTypeName::IdentifierReference(name) if name.name.as_str() == "const"))
}

/// The return type's languages. An `async` function returns a Promise and a generator returns
/// an iterator: both are objects whatever the annotation names.
fn returns_of(
    object: bool,
    annotation: Option<&TSTypeAnnotation<'_>>,
    names: &TypeNames<'_>,
) -> u16 {
    if object {
        language_bit(crate::ValueType::Object)
    } else {
        annotation.map_or(DECLARED_ANY, |annotation| {
            declared_language_in(&annotation.type_annotation, names)
        })
    }
}

/// The `this` parameter's languages. A named type stays open (`DECLARED_ANY`): it may be an
/// alias of a primitive or a type parameter, which no syntax tells apart from a class.
fn this_of(parameter: Option<&TSThisParameter<'_>>, names: &TypeNames<'_>) -> u16 {
    parameter
        .and_then(|parameter| parameter.type_annotation.as_deref())
        .map_or(DECLARED_ANY, |annotation| {
            declared_language_in(&annotation.type_annotation, names)
        })
}

/// The languages of an annotated rest parameter's elements: `...xs: T[]` and `...xs: Array<T>`
/// hold `T`s.
fn rest_of(params: &FormalParameters<'_>, names: &TypeNames<'_>) -> u16 {
    let Some(annotation) = params
        .rest
        .as_ref()
        .and_then(|rest| rest.type_annotation.as_deref())
    else {
        return DECLARED_ANY;
    };
    element_languages(&annotation.type_annotation, names)
}

#[cfg(test)]
mod tests;
