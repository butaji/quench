//! The decorator lowering's statements as AST nodes, built with the AST builder over the
//! decorator expressions and class nodes it moves in. Generated nodes carry the decorated
//! declaration's span, as the reparsed text did; moved nodes keep theirs.

use super::*;

mod builders;

/// What a decoration's calls receive: the class itself (`C`), or a member of the class (its
/// target `$$quench_t` at the member's key).
#[derive(Clone, Copy)]
enum DecoratorTarget<'s> {
    Class(&'s str),
    Member(&'s MemberKey),
}

/// Each parameter decorator's slot after the `count` decorators, with its parameter index.
fn parameter_slots(count: usize, parameters: &[(usize, Expression<'_>)]) -> Vec<(usize, usize)> {
    parameters
        .iter()
        .enumerate()
        .map(|(offset, (index, _))| (count + offset, *index))
        .collect()
}

/// `import * as N from "source";` for each metadata namespace, at the head of a program.
pub(super) fn metadata_imports<'a>(
    allocator: &'a Allocator,
    namespaces: &[(String, String)],
) -> ArenaVec<'a, Statement<'a>> {
    let emit = Emit::new(allocator, Span::empty(0));
    let imports: Vec<Statement<'a>> = namespaces
        .iter()
        .map(|(source, namespace)| emit.namespace_import(source, namespace))
        .collect();
    emit.many(imports)
}

pub(super) use crate::compile::typescript::ast_build::Emit;

impl<'a> Emit<'a> {
    /// `let C = class C {…};`, or `export let C = …;` for a module's class.
    pub(super) fn class_binding(
        &self,
        name: &str,
        class: ArenaBox<'a, Class<'a>>,
        how: Export<'_>,
    ) -> Statement<'a> {
        let declarator = self.init_declarator(name, Expression::ClassExpression(class));
        let declaration = Declaration::new_variable_declaration(
            self.span,
            VariableDeclarationKind::Let,
            self.one(declarator),
            false,
            &self.ast,
        );
        match how {
            Export::Module => Statement::new_export_declaration(self.span, declaration, &self.ast),
            Export::None | Export::Namespace(_) => Statement::from(declaration),
        }
    }

    /// `let $$quench_C_k0, …;`: the bindings the class's decorated computed keys are evaluated
    /// into, declared before the class evaluates them; none for a class with no such key.
    pub(super) fn computed_key_bindings(&self, bindings: &[String]) -> Option<Statement<'a>> {
        (!bindings.is_empty()).then(|| {
            let declarators = bindings
                .iter()
                .map(|name| self.declarator(name, None))
                .collect();
            self.variables(VariableDeclarationKind::Let, declarators)
        })
    }

    /// `N.C = C;` for a class of namespace `N`.
    pub(super) fn publish(&self, namespace: &str, name: &str) -> Statement<'a> {
        let property = IdentifierName::new(self.span, self.text(name), &self.ast);
        let target = AssignmentTarget::new_static_member_expression(
            self.span,
            self.identifier(namespace),
            property,
            false,
            &self.ast,
        );
        let value = Expression::new_assignment_expression(
            self.span,
            AssignmentOperator::Assign,
            target,
            self.identifier(name),
            &self.ast,
        );
        self.statement(value)
    }

    /// One decoration as a block, in tsc's order: the temporaries (the target of a member,
    /// then the decorators and parameter decorators in source order), the descriptor of a
    /// member, the metadata, the parameter decorators in reverse, the decorators in reverse,
    /// and a member's descriptor defined.
    pub(super) fn decoration(&self, class: &str, decoration: Decoration<'a>) -> Statement<'a> {
        let Decoration {
            is_static,
            key,
            has_descriptor,
            decorators,
            parameters,
            metadata,
        } = decoration;
        let count = decorators.len();
        let slots = parameter_slots(count, &parameters);
        let values: Vec<Expression<'a>> = decorators
            .into_iter()
            .chain(parameters.into_iter().map(|(_, value)| value))
            .collect();
        let statements = match key {
            None => self.class_statements(class, values, metadata, &slots, count),
            Some(key) => self.member_statements(
                class,
                &key,
                is_static,
                has_descriptor,
                values,
                metadata,
                &slots,
                count,
            ),
        };
        Statement::new_block_statement(self.span, self.many(statements), &self.ast)
    }

    /// A class's statements: the temporaries of its decorators, then its applications.
    fn class_statements(
        &self,
        class: &str,
        values: Vec<Expression<'a>>,
        metadata: Vec<(&'static str, Runtime)>,
        slots: &[(usize, usize)],
        count: usize,
    ) -> Vec<Statement<'a>> {
        let mut statements = Vec::new();
        statements.extend(self.temporaries(None, values));
        statements.extend(self.applications(DecoratorTarget::Class(class), metadata, slots, count));
        statements
    }

    /// A member's statements: its target, its descriptor, its applications, and its definition.
    fn member_statements(
        &self,
        class: &str,
        key: &MemberKey,
        is_static: bool,
        has_descriptor: bool,
        values: Vec<Expression<'a>>,
        metadata: Vec<(&'static str, Runtime)>,
        slots: &[(usize, usize)],
        count: usize,
    ) -> Vec<Statement<'a>> {
        let mut statements = Vec::new();
        let site = DecoratorTarget::Member(key);
        let target = if is_static {
            self.identifier(class)
        } else {
            self.member(self.identifier(class), "prototype")
        };
        statements.extend(self.temporaries(Some(target), values));
        let descriptor = if has_descriptor {
            self.descriptor(site)
        } else {
            self.void_zero()
        };
        statements.push(self.variables(
            VariableDeclarationKind::Let,
            vec![self.init_declarator("$$quench_r", descriptor)],
        ));
        statements.extend(self.applications(site, metadata, slots, count));
        statements.push(self.define(site));
        statements
    }

    /// `const $$quench_t = target, $$quench_d0 = …;`: the target (for a member) and each
    /// decorator's value, bound once in source order.
    fn temporaries(
        &self,
        target: Option<Expression<'a>>,
        values: Vec<Expression<'a>>,
    ) -> Option<Statement<'a>> {
        let mut declarators = Vec::new();
        if let Some(target) = target {
            declarators.push(self.init_declarator("$$quench_t", target));
        }
        for (slot, value) in values.into_iter().enumerate() {
            declarators.push(self.init_declarator(&format!("$$quench_d{slot}"), value));
        }
        (!declarators.is_empty())
            .then(|| self.variables(VariableDeclarationKind::Const, declarators))
    }

    /// `$$quench_r = Object.getOwnPropertyDescriptor($$quench_t, "key");`'s initializer.
    fn descriptor(&self, site: DecoratorTarget<'_>) -> Expression<'a> {
        let callee = self.member(self.identifier("Object"), "getOwnPropertyDescriptor");
        self.call(callee, vec![self.target(site), self.property_key(site)])
    }

    /// `if (typeof Reflect === "object" && typeof Reflect.metadata === "function") { … }`
    /// (the metadata, last first), then the parameter decorators and the decorators.
    fn applications(
        &self,
        site: DecoratorTarget<'_>,
        metadata: Vec<(&'static str, Runtime)>,
        slots: &[(usize, usize)],
        count: usize,
    ) -> Vec<Statement<'a>> {
        let mut statements = vec![self.metadata_block(site, metadata)];
        for &(slot, index) in slots.iter().rev() {
            let callee = self.identifier(&format!("$$quench_d{slot}"));
            statements
                .push(self.statement(self.call(callee, self.parameter_arguments(site, index))));
        }
        for slot in (0..count).rev() {
            statements.push(self.apply(site, self.identifier(&format!("$$quench_d{slot}"))));
        }
        statements
    }

    fn metadata_block(
        &self,
        site: DecoratorTarget<'_>,
        metadata: Vec<(&'static str, Runtime)>,
    ) -> Statement<'a> {
        let object = self.compare(
            self.typeof_(self.identifier("Reflect")),
            BinaryOperator::StrictEquality,
            self.string_literal("object"),
        );
        let function = self.compare(
            self.typeof_(self.member(self.identifier("Reflect"), "metadata")),
            BinaryOperator::StrictEquality,
            self.string_literal("function"),
        );
        let applied: Vec<Statement<'a>> = metadata
            .into_iter()
            .rev()
            .map(|(name, value)| {
                let callee = self.member(self.identifier("Reflect"), "metadata");
                let metadata =
                    self.call(callee, vec![self.string_literal(name), self.runtime(value)]);
                self.apply(site, metadata)
            })
            .collect();
        let body = Statement::new_block_statement(self.span, self.many(applied), &self.ast);
        Statement::new_if_statement(self.span, self.and(object, function), body, None, &self.ast)
    }

    /// `result = callee(site…) || result;`, the result being the class or the descriptor.
    fn apply(&self, site: DecoratorTarget<'_>, callee: Expression<'a>) -> Statement<'a> {
        let result = Self::result(site);
        let call = self.call(callee, self.applied_arguments(site));
        let value = self.or(call, self.identifier(result));
        self.statement(self.assign_named(result, value))
    }

    /// `$$quench_r && Object.defineProperty($$quench_t, "key", $$quench_r);`
    fn define(&self, site: DecoratorTarget<'_>) -> Statement<'a> {
        let callee = self.member(self.identifier("Object"), "defineProperty");
        let define = self.call(
            callee,
            vec![
                self.target(site),
                self.property_key(site),
                self.identifier("$$quench_r"),
            ],
        );
        self.statement(self.and(self.identifier("$$quench_r"), define))
    }

    /// `import * as N from "source";`
    fn namespace_import(&self, source: &str, namespace: &str) -> Statement<'a> {
        let local = BindingIdentifier::new(self.span, self.text(namespace), &self.ast);
        let specifier = ImportNamespaceSpecifier::boxed(self.span, local, &self.ast);
        let specifier = ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier);
        let literal = StringLiteral::new(
            self.span,
            self.text(source),
            Some(self.text(&enums::quote(source)).into()),
            &self.ast,
        );
        Statement::new_import_declaration(
            self.span,
            Some(self.one(specifier)),
            literal,
            None,
            None,
            ImportOrExportKind::Value,
            &self.ast,
        )
    }

    /// The class (`C`) or the member's target (`$$quench_t`).
    fn target(&self, site: DecoratorTarget<'_>) -> Expression<'a> {
        match site {
            DecoratorTarget::Class(name) => self.identifier(name),
            DecoratorTarget::Member(_) => self.identifier("$$quench_t"),
        }
    }

    /// `void 0` for the class, the member's key otherwise.
    fn property_key(&self, site: DecoratorTarget<'_>) -> Expression<'a> {
        match site {
            DecoratorTarget::Class(_) => self.void_zero(),
            DecoratorTarget::Member(MemberKey::Name(name)) => self.string_literal(name),
            DecoratorTarget::Member(MemberKey::Computed(binding)) => self.identifier(binding),
        }
    }

    fn result(site: DecoratorTarget<'_>) -> &str {
        match site {
            DecoratorTarget::Class(name) => name,
            DecoratorTarget::Member(_) => "$$quench_r",
        }
    }

    /// The arguments of a decorator or metadata call: the class, or the target, key and descriptor.
    fn applied_arguments(&self, site: DecoratorTarget<'_>) -> Vec<Expression<'a>> {
        match site {
            DecoratorTarget::Class(name) => vec![self.identifier(name)],
            DecoratorTarget::Member(_) => vec![
                self.target(site),
                self.property_key(site),
                self.identifier("$$quench_r"),
            ],
        }
    }

    /// The arguments of a parameter decorator: the target, the key and the parameter's index.
    fn parameter_arguments(&self, site: DecoratorTarget<'_>, index: usize) -> Vec<Expression<'a>> {
        vec![
            self.target(site),
            self.property_key(site),
            self.number_literal(index),
        ]
    }

    /// A metadata value's expression: a global, `void 0`, or a reference that is a
    /// constructor at run time, else `Object`.
    fn runtime(&self, value: Runtime) -> Expression<'a> {
        match value {
            Runtime::Global(name) => self.identifier(name),
            Runtime::Void => self.void_zero(),
            Runtime::Guarded(reference) => self.constructor_or_object(None, &reference),
            Runtime::Qualified(reference) => {
                self.constructor_or_object(Some(&reference.binding), &reference)
            }
            Runtime::Array(items) => {
                let elements: Vec<ArrayExpressionElement<'a>> = items
                    .into_iter()
                    .map(|item| ArrayExpressionElement::from(self.runtime(item)))
                    .collect();
                Expression::new_array_expression(self.span, self.many(elements), &self.ast)
            }
        }
    }

    /// `(typeof R === "function" ? R : Object)`, with `typeof B !== "undefined" && B !== null &&`
    /// first when the root `B` may be missing.
    fn constructor_or_object(
        &self,
        root: Option<&Binding>,
        reference: &Reference,
    ) -> Expression<'a> {
        let function = self.compare(
            self.typeof_(self.reference(reference)),
            BinaryOperator::StrictEquality,
            self.string_literal("function"),
        );
        let test = match root {
            None => function,
            Some(root) => {
                let defined = self.compare(
                    self.typeof_(self.binding(root)),
                    BinaryOperator::StrictInequality,
                    self.string_literal("undefined"),
                );
                let present = self.compare(
                    self.binding(root),
                    BinaryOperator::StrictInequality,
                    Expression::new_null_literal(self.span, &self.ast),
                );
                self.and(self.and(defined, present), function)
            }
        };
        let conditional =
            self.conditional(test, self.reference(reference), self.identifier("Object"));
        Expression::new_parenthesized_expression(self.span, conditional, &self.ast)
    }

    fn binding(&self, binding: &Binding) -> Expression<'a> {
        match binding {
            Binding::Name(name) => self.identifier(name),
            Binding::This => Expression::new_this_expression(self.span, &self.ast),
            Binding::Imported { namespace, name } => {
                self.computed(self.identifier(namespace), self.string_literal(name))
            }
        }
    }

    fn reference(&self, reference: &Reference) -> Expression<'a> {
        reference
            .members
            .iter()
            .fold(self.binding(&reference.binding), |object, member| {
                self.member(object, member)
            })
    }
}
