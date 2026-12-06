//! TypeScript as the compiler's own input language.
//!
//! A typed tree holds two kinds of nodes. Declarations that only describe values
//! (interfaces, aliases, overload signatures, `declare`, abstract members, index
//! signatures, type-only module syntax) move into the program's declared
//! environment (`Declarations`), where they stay addressable by name and source
//! range; code generation never sees them. Declarations with run-time meaning
//! (enums, namespaces, parameter properties, `import x = …`, `export =`) become
//! the JavaScript nodes of that meaning, in place, with every annotation left on
//! its node: a parameter property keeps its declared type on its parameter, an
//! enum's folded member values are recorded as constants.
//!
//! Every parse of typed text goes through `lazy_bodies::parse`, so a body compiled
//! later (lazily, streamed, on first call) is admitted exactly as at load.

use super::enum_ast;
use super::enum_folding;
use super::enums::{self, Computed, Member, Value};
use super::module_ast;
use super::namespace_ast;
use oxc_allocator::{Allocator, Box as ArenaBox, TakeIn, Vec as ArenaVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{VisitMut, walk_mut};
use oxc_span::{GetSpan, SourceType, Span};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::bytecode::{DeclaredKind, DeclaredTypes, EnumConstant};
use namespaces::namespace_instantiated;

mod class_members;
mod declared_kinds;
mod decorators;
mod enumerations;
mod module_items;
mod namespaces;
mod visit;
use declared_kinds::declared_kind;

/// Admit a typed tree: the declared environment out, run-time meaning in.
pub(in crate::compile) fn admit<'a>(
    allocator: &'a Allocator,
    program: &mut Program<'a>,
    declarations: &mut DeclaredTypes,
) {
    // Before the class bodies change: signature-only members and parameter modifiers are still in place.
    {
        // The saved top-level names of the program, or of the program a body belongs to, shadowed by
        // what this tree declares; saved again for the bodies compiled from it (`TypeNames::resolved`).
        let names = super::TypeNames::of(program, declarations.type_names.clone());
        super::fields::collect(program, &names, declarations);
        super::signatures::collect(program, &names, declarations);
        declarations.type_names = Some(names.resolved());
    }
    let bindings = if program.source_text.contains("enum") {
        binding_counts(program)
    } else {
        FxHashMap::default()
    };
    let folded = enum_folding::foldable(program, &bindings);
    let mut admit = Admit {
        allocator,
        declarations,
        type_names: FxHashSet::default(),
        lexical: false,
        bindings,
        const_enums: FxHashMap::default(),
        folded,
        imports: if program.source_text.contains('@') {
            decorators::import_bindings(program)
        } else {
            FxHashMap::default()
        },
        metadata_namespaces: Vec::new(),
    };
    admit.visit_program(program);
    admit.drop_type_exports(&mut program.body);
    admit.import_metadata_namespaces(&mut program.body);
}

struct Admit<'a, 'd> {
    allocator: &'a Allocator,
    declarations: &'d mut DeclaredTypes,
    /// Top-level names that denote only types, so `export { T }` exports nothing at run time.
    type_names: FxHashSet<String>,
    /// The current statement list is a block's (or a namespace body's): its generated
    /// bindings are `let`, so they stay in it as tsc's function-scoped ones do.
    lexical: bool,
    /// How many bindings of each name the program declares.
    bindings: FxHashMap<String, u32>,
    /// The folded members of each `const enum` whose name binds nothing else: tsc's
    /// semantics inline their reads, so `E.X` is the constant (no load at run time). A plain
    /// enum in `folded` inlines the same way once its declaration is admitted, so the reads
    /// after it see the constants.
    const_enums: FxHashMap<String, FxHashMap<String, Value>>,
    /// The plain enums whose member reads may fold (`enum_folding`).
    folded: FxHashSet<String>,
    /// Value import bindings by local name: source, and imported name (`None`: a namespace).
    /// Decorator metadata reads an imported class through a namespace import of its module,
    /// so a name that turns out to be a type there links (as `Object`) instead of failing.
    imports: FxHashMap<String, (String, Option<String>)>,
    /// The namespace imports metadata reads through: source, local name.
    metadata_namespaces: Vec<(String, String)>,
}

/// How a declaration is exported: not, from the module, or from namespace `N`.
#[derive(Clone, Copy)]
pub(super) enum Export<'n> {
    None,
    Module,
    Namespace(&'n str),
}

/// A statement the admission produced, and whether its children were admitted already.
type Produced<'a> = (Statement<'a>, bool);

impl<'a> Admit<'a, '_> {
    fn keyword(&self) -> &'static str {
        if self.lexical { "let" } else { "var" }
    }

    fn declare(&mut self, kind: DeclaredKind, name: Option<&str>, span: Span) {
        self.declarations.declare(kind, name, span);
    }

    /// JavaScript statements of `text`, at `span` of the typed source.
    fn javascript(&self, text: &str, span: Span) -> ArenaVec<'a, Statement<'a>> {
        let text = self.allocator.alloc_str(text);
        let parsed = oxc_parser::Parser::new(self.allocator, text, SourceType::mjs()).parse();
        debug_assert!(
            parsed.diagnostics.is_empty(),
            "admitted TypeScript emits valid JavaScript: {text}"
        );
        let mut program = parsed.program;
        SetSpans(span).visit_program(&mut program);
        program.body
    }

    /// Admit a statement list (of a namespace body when `namespace` names it).
    fn statements(
        &mut self,
        input: ArenaVec<'a, Statement<'a>>,
        namespace: Option<&str>,
    ) -> ArenaVec<'a, Statement<'a>> {
        let mut seen = FxHashSet::default();
        let mut output = ArenaVec::with_capacity_in(input.len(), &self.allocator);
        for statement in input {
            for (mut statement, admitted) in self.statement(statement, namespace, &mut seen) {
                if !admitted {
                    self.visit_statement(&mut statement);
                }
                output.push(statement);
            }
        }
        output
    }

    fn statement(
        &mut self,
        statement: Statement<'a>,
        namespace: Option<&str>,
        seen: &mut FxHashSet<String>,
    ) -> Vec<Produced<'a>> {
        match statement {
            Statement::ImportDeclaration(import) => self.import(import),
            Statement::ExportDeclaration(mut export) => {
                let declaration = export.declaration.take_in(&self.allocator);
                let how = namespace.map_or(Export::Module, Export::Namespace);
                self.declaration(declaration, export.span, how, Some(export), seen)
            }
            Statement::ExportNamedDeclaration(export) => self.export_list(export),
            Statement::ExportFromDeclaration(export) => self.export_from(export),
            Statement::ExportAllDeclaration(export) if export.export_kind.is_type() => {
                self.declare(DeclaredKind::ModuleType, None, export.span);
                Vec::new()
            }
            Statement::ExportDefaultDeclaration(export) => self.export_default(export),
            Statement::TSExportAssignment(mut assignment) => {
                let span = assignment.span;
                let expression = assignment.expression.take_in(&self.allocator);
                vec![(
                    module_ast::export_assignment(self.allocator, expression, span),
                    false,
                )]
            }
            Statement::TSNamespaceExportDeclaration(declaration) => {
                self.declare(
                    DeclaredKind::ModuleType,
                    Some(declaration.id.name.as_str()),
                    declaration.span,
                );
                Vec::new()
            }
            statement if statement.is_declaration() => self.bare_declaration(statement, seen),
            statement => vec![(statement, false)],
        }
    }

    /// A declaration statement admitted with no `export` wrapper.
    fn bare_declaration(
        &mut self,
        statement: Statement<'a>,
        seen: &mut FxHashSet<String>,
    ) -> Vec<Produced<'a>> {
        let declaration =
            Declaration::try_from(statement).unwrap_or_else(|()| unreachable!("a declaration"));
        let span = declaration.span();
        self.declaration(declaration, span, Export::None, None, seen)
    }

    /// Record a declaration that has no run-time meaning; false when it has one.
    fn type_declaration(&mut self, declaration: &Declaration<'a>) -> bool {
        let Some((kind, name, span)) = declared_kind(declaration) else {
            return false;
        };
        if let Some(name) = name
            && matches!(
                kind,
                DeclaredKind::Interface | DeclaredKind::TypeAlias | DeclaredKind::Namespace
            )
        {
            self.type_names.insert(name.to_owned());
        }
        self.declare(kind, name, span);
        true
    }

    /// Admit a declaration whose statement covers `span`; `export` is its `export` wrapper.
    fn declaration(
        &mut self,
        declaration: Declaration<'a>,
        span: Span,
        how: Export<'_>,
        export: Option<ArenaBox<'a, ExportDeclaration<'a>>>,
        seen: &mut FxHashSet<String>,
    ) -> Vec<Produced<'a>> {
        if self.type_declaration(&declaration) {
            return Vec::new();
        }
        match declaration {
            Declaration::TSEnumDeclaration(enumeration) => self.enumeration(enumeration, how, seen),
            Declaration::TSNamespaceDeclaration(namespace) => {
                self.namespace(namespace, span, how, seen)
            }
            Declaration::TSImportEqualsDeclaration(alias) => self.import_equals(alias, span, how),
            declaration => {
                let declaration = match declaration {
                    Declaration::ClassDeclaration(class) => {
                        match self.decorated_class(class, span, how) {
                            Ok((name, produced)) => {
                                seen.insert(name);
                                return produced;
                            }
                            Err(class) => Declaration::ClassDeclaration(class),
                        }
                    }
                    declaration => declaration,
                };
                let bindings = bound_names(&declaration);
                seen.extend(bindings.iter().cloned());
                self.produced_declaration(declaration, span, how, export, &bindings)
            }
        }
    }

    /// The statements a declaration admitted with `bindings` produces: the declaration itself,
    /// in its `export` wrapper when it has one, followed by the namespace's published bindings
    /// when it is a namespace's export.
    fn produced_declaration(
        &self,
        declaration: Declaration<'a>,
        span: Span,
        how: Export<'_>,
        export: Option<ArenaBox<'a, ExportDeclaration<'a>>>,
        bindings: &[String],
    ) -> Vec<Produced<'a>> {
        match (how, export) {
            (Export::Namespace(namespace), _) => {
                let mut produced = vec![(Statement::from(declaration), false)];
                let published = namespace_ast::publish(self.allocator, span, namespace, bindings);
                produced.extend(published.into_iter().map(|statement| (statement, true)));
                produced
            }
            (_, Some(mut export)) => {
                export.declaration = declaration;
                vec![(Statement::ExportDeclaration(export), false)]
            }
            (_, None) => vec![(Statement::from(declaration), false)],
        }
    }
}

fn qualified_text(name: &TSQualifiedName<'_>) -> String {
    let left = match &name.left {
        TSTypeName::IdentifierReference(identifier) => identifier.name.to_string(),
        TSTypeName::QualifiedName(left) => qualified_text(left),
        TSTypeName::ThisExpression(_) => "this".to_owned(),
    };
    format!("{left}.{}", name.right.name)
}

fn bound_names(declaration: &Declaration<'_>) -> Vec<String> {
    match declaration {
        Declaration::VariableDeclaration(variables) => variables
            .declarations
            .iter()
            .flat_map(|declarator| declarator.id.get_binding_identifiers())
            .map(|binding| binding.name.to_string())
            .collect(),
        Declaration::FunctionDeclaration(function) => {
            function.id.iter().map(|id| id.name.to_string()).collect()
        }
        Declaration::ClassDeclaration(class) => {
            class.id.iter().map(|id| id.name.to_string()).collect()
        }
        _ => Vec::new(),
    }
}

/// Replace the placeholders `$$quench_ts_<n>` of generated statements with `values[n]`.
fn fill<'a>(statements: &mut ArenaVec<'a, Statement<'a>>, values: Vec<Expression<'a>>) {
    struct Fill<'a> {
        values: Vec<Option<Expression<'a>>>,
    }
    impl<'a> VisitMut<'a> for Fill<'a> {
        fn visit_expression(&mut self, expression: &mut Expression<'a>) {
            if let Expression::Identifier(identifier) = expression
                && let Some(index) = identifier
                    .name
                    .strip_prefix("$$quench_ts_")
                    .and_then(|n| n.parse::<usize>().ok())
                && let Some(value) = self.values.get_mut(index).and_then(Option::take)
            {
                *expression = value;
                return;
            }
            walk_mut::walk_expression(self, expression);
        }
    }
    let mut fill = Fill {
        values: values.into_iter().map(Some).collect(),
    };
    for statement in statements.iter_mut() {
        fill.visit_statement(statement);
    }
}

struct SetSpans(Span);

impl<'a> VisitMut<'a> for SetSpans {
    fn visit_span(&mut self, span: &mut Span) {
        *span = self.0;
    }
}

/// `E.X` or `E["X"]`: the enum and member a read names.
fn enum_member_read<'e>(expression: &'e Expression<'_>) -> Option<(&'e str, &'e str)> {
    match expression {
        Expression::StaticMemberExpression(member) => match &member.object {
            Expression::Identifier(object) => {
                Some((object.name.as_str(), member.property.name.as_str()))
            }
            _ => None,
        },
        Expression::ComputedMemberExpression(member) => {
            match (&member.object, &member.expression) {
                (Expression::Identifier(object), Expression::StringLiteral(key)) => {
                    Some((object.name.as_str(), key.value.as_str()))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// How many bindings of each name `program` declares (an inlined `const enum` name must
/// denote the enum wherever it is read).
fn binding_counts(program: &Program<'_>) -> FxHashMap<String, u32> {
    use oxc_ast_visit::Visit;
    struct Counts(FxHashMap<String, u32>);
    impl<'a> Visit<'a> for Counts {
        fn visit_binding_identifier(&mut self, identifier: &BindingIdentifier<'a>) {
            *self.0.entry(identifier.name.to_string()).or_default() += 1;
        }
    }
    let mut counts = Counts(FxHashMap::default());
    counts.visit_program(program);
    counts.0
}

/// The assignment target an expression under type assertions denotes, if it denotes one.
fn plain_target(expression: Expression<'_>) -> Result<SimpleAssignmentTarget<'_>, Expression<'_>> {
    match expression {
        Expression::Identifier(identifier) => Ok(
            SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier),
        ),
        Expression::ParenthesizedExpression(inner) => plain_target(inner.unbox().expression),
        Expression::TSAsExpression(inner) => plain_target(inner.unbox().expression),
        Expression::TSSatisfiesExpression(inner) => plain_target(inner.unbox().expression),
        Expression::TSNonNullExpression(inner) => plain_target(inner.unbox().expression),
        Expression::TSTypeAssertion(inner) => plain_target(inner.unbox().expression),
        expression if expression.is_member_expression() => Ok(SimpleAssignmentTarget::from(
            MemberExpression::try_from(expression)
                .unwrap_or_else(|_| unreachable!("a member expression")),
        )),
        expression => Err(expression),
    }
}

/// Drops the type-only specifiers of an export list (`export { type T }`), declaring each as a
/// module type; the export keeps its other specifiers and its evaluation edge.
fn strip_type_only_exports(
    declared: &mut DeclaredTypes,
    specifiers: &mut ArenaVec<'_, ExportSpecifier<'_>>,
) {
    specifiers.retain(|specifier| {
        if !specifier.export_kind.is_type() {
            return true;
        }
        declared.declare(
            DeclaredKind::ModuleType,
            Some(&specifier.exported.name()),
            specifier.span,
        );
        false
    });
}
