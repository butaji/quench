//! Namespace declarations of the admitted program: the admission of each one's body, and whether a
//! namespace has run-time content.

use super::*;

impl<'a> Admit<'a, '_> {
    /// `namespace A.B { … }`: the namespace objects, then the body as a block in which
    /// each export is published on its object after its declaration.
    pub(super) fn namespace(
        &mut self,
        namespace: ArenaBox<'a, TSNamespaceDeclaration<'a>>,
        span: Span,
        how: Export<'_>,
        seen: &mut FxHashSet<String>,
    ) -> Vec<Produced<'a>> {
        let mut names = vec![namespace.id.name.to_string()];
        let mut body = namespace.unbox().body;
        let block = loop {
            match body {
                TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
                    names.push(inner.id.name.to_string());
                    body = inner.unbox().body;
                }
                TSNamespaceDeclarationBody::TSModuleBlock(block) => break block,
            }
        };
        let first = seen.insert(names[0].clone());
        let kind = self.namespace_declaration_kind();
        let mut produced: Vec<Produced<'a>> =
            namespace_ast::head(self.allocator, span, &names[0], first, how, kind)
                .into_iter()
                .map(|statement| (statement, true))
                .collect();
        let innermost = names.last().cloned().unwrap_or_default();
        let lexical = std::mem::replace(&mut self.lexical, true);
        let statements = self.statements(block.unbox().body, Some(&innermost));
        self.lexical = lexical;
        produced.push((
            namespace_ast::body(self.allocator, span, &names, statements),
            true,
        ));
        produced
    }

    /// The declaration kind of a namespace's objects: `let` in a lexical scope, `var` otherwise.
    fn namespace_declaration_kind(&self) -> VariableDeclarationKind {
        if self.lexical {
            VariableDeclarationKind::Let
        } else {
            VariableDeclarationKind::Var
        }
    }
}

/// Whether a namespace has run-time content (tsc's "instantiated" namespace).
pub(super) fn namespace_instantiated(namespace: &TSNamespaceDeclaration<'_>) -> bool {
    match &namespace.body {
        TSNamespaceDeclarationBody::TSModuleBlock(block) => {
            block.body.iter().any(statement_instantiated)
        }
        TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
            !inner.declare && namespace_instantiated(inner)
        }
    }
}

fn statement_instantiated(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::EmptyStatement(_) => false,
        Statement::ImportDeclaration(import) => !import.import_kind.is_type(),
        Statement::ExportDeclaration(export) => declaration_instantiated(&export.declaration),
        Statement::ExportNamedDeclaration(export) => !export.export_kind.is_type(),
        _ => statement
            .as_declaration()
            .is_none_or(declaration_instantiated),
    }
}

fn declaration_instantiated(declaration: &Declaration<'_>) -> bool {
    match declaration {
        Declaration::TSTypeAliasDeclaration(_)
        | Declaration::TSInterfaceDeclaration(_)
        | Declaration::TSGlobalDeclaration(_)
        | Declaration::TSExternalModuleDeclaration(_) => false,
        Declaration::VariableDeclaration(variables) => !variables.declare,
        Declaration::FunctionDeclaration(function) => !function.declare && function.body.is_some(),
        Declaration::ClassDeclaration(class) => !class.declare,
        Declaration::TSEnumDeclaration(enumeration) => !enumeration.declare,
        Declaration::TSNamespaceDeclaration(namespace) => {
            !namespace.declare && namespace_instantiated(namespace)
        }
        Declaration::TSImportEqualsDeclaration(alias) => !alias.import_kind.is_type(),
    }
}
