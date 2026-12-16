//! Cold compile-time items of `compile`, kept in this module to keep `compile` within its size.
use super::*;

/// Gives `program`, when it `inherits` strictness (eval code in strict code), a leading
/// `"use strict"` directive unless it has one, and says whether it did: inherited strictness is
/// no directive of its text, and OXC's checks see it only as one. The caller removes it before
/// code generation, where a directive would be the program's completion value.
pub(super) fn add_use_strict<'a>(
    program: &mut Program<'a>,
    allocator: &'a Allocator,
    inherits: bool,
) -> bool {
    let added = inherits && !program.has_use_strict_directive();
    if added {
        program.directives.insert(
            0,
            oxc_ast::ast::Directive::new_use_strict(&oxc_ast::builder::AstBuilder::new(allocator)),
        );
    }
    added
}
pub(crate) fn module_default_binding(module_name: &str) -> String {
    format!("\0quench:module-default:{module_name}")
}

pub(super) fn static_declaration_exports(
    declaration: &Declaration<'_>,
    output: &mut Vec<(String, String)>,
) -> Option<()> {
    let mut names = Vec::new();
    match declaration {
        Declaration::VariableDeclaration(declaration) => {
            for declarator in &declaration.declarations {
                early::collect_pattern_names(&declarator.id, &mut names);
            }
        }
        Declaration::FunctionDeclaration(function) => {
            names.push(function.id.as_ref()?.name.to_string());
        }
        Declaration::ClassDeclaration(class) => {
            names.push(class.id.as_ref()?.name.to_string());
        }
        _ => return None,
    }
    output.extend(names.into_iter().map(|name| (name.clone(), name)));
    Some(())
}

pub(super) fn module_requests(statements: &[Statement<'_>]) -> Vec<ModuleRequest> {
    let mut requests = Vec::new();
    for statement in statements {
        match statement {
            Statement::ImportDeclaration(import) => {
                let phase = module_request_phase(import.phase);
                push_module_request(
                    &mut requests,
                    import.source.value.to_string(),
                    phase,
                    import_module_type(import.with_clause.as_deref()),
                );
            }
            Statement::ExportFromDeclaration(export) => push_module_request(
                &mut requests,
                export.source.value.to_string(),
                ModuleRequestPhase::Evaluation,
                import_module_type(export.with_clause.as_deref()),
            ),
            Statement::ExportAllDeclaration(export) => push_module_request(
                &mut requests,
                export.source.value.to_string(),
                ModuleRequestPhase::Evaluation,
                import_module_type(export.with_clause.as_deref()),
            ),
            _ => {}
        }
    }
    requests
}

pub(super) fn import_module_type(clause: Option<&WithClause<'_>>) -> Option<String> {
    clause?.with_entries.iter().find_map(|attribute| {
        let key = match &attribute.key {
            ImportAttributeKey::Identifier(key) => key.name.as_str(),
            ImportAttributeKey::StringLiteral(key) => key.value.as_str(),
        };
        (key == "type").then(|| attribute.value.value.to_string())
    })
}

pub(super) fn module_request_phase(phase: Option<ImportPhase>) -> ModuleRequestPhase {
    match phase {
        Some(ImportPhase::Defer) => ModuleRequestPhase::Defer,
        Some(ImportPhase::Source) => ModuleRequestPhase::Source,
        None => ModuleRequestPhase::Evaluation,
    }
}

pub(super) fn module_import_bindings(statements: &[Statement<'_>]) -> Vec<ModuleImportBinding> {
    statements
        .iter()
        .filter_map(|statement| match statement {
            Statement::ImportDeclaration(import) => Some((
                import.source.value.to_string(),
                module_request_phase(import.phase),
                import_module_type(import.with_clause.as_deref()),
                import.specifiers.as_ref(),
            )),
            _ => None,
        })
        .flat_map(|(source, phase, module_type, specifiers)| {
            specifiers.into_iter().flatten().map(move |specifier| {
                let (imported, local) = match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(specifier) => (
                        ModuleImportName::Named(module_export_name(&specifier.imported)),
                        specifier.local.name.to_string(),
                    ),
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) => (
                        ModuleImportName::Named("default".into()),
                        specifier.local.name.to_string(),
                    ),
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) => (
                        ModuleImportName::Namespace,
                        specifier.local.name.to_string(),
                    ),
                };
                ModuleImportBinding {
                    source: source.clone(),
                    phase,
                    module_type: module_type.clone(),
                    imported,
                    local,
                }
            })
        })
        .collect()
}

pub(super) fn push_module_request(
    requests: &mut Vec<ModuleRequest>,
    source: String,
    phase: ModuleRequestPhase,
    module_type: Option<String>,
) {
    if !requests.iter().any(|request| {
        request.source == source && request.phase == phase && request.module_type == module_type
    }) {
        requests.push(ModuleRequest {
            source,
            phase,
            module_type,
        });
    }
}

/// The functions and arrows written in `program`, each of which the compiler emits.
/// The module records `Compiler::program` reads from the tree for `Compiler::finish`.
pub(super) struct ModuleParts {
    pub(super) requests: Vec<crate::bytecode::ModuleRequest>,
    pub(super) imports: Vec<crate::bytecode::ModuleImportBinding>,
    pub(super) link_plan: Option<crate::bytecode::ModuleLinkPlan>,
}

pub(super) fn has_top_level_await(statements: &[Statement<'_>]) -> bool {
    struct AwaitFinder;
    impl<'a> ast_visit::AstVisitor<'a> for AwaitFinder {
        fn interests(&self) -> ast_visit::AstInterests {
            ast_visit::AstInterests::visit(&[
                ast_visit::AstKind::ForOfStatement,
                ast_visit::AstKind::VariableDeclaration,
            ])
            .with_skip(ast_visit::AstMask::FUNCTIONS_AND_ARROWS)
            .with_stop(ast_visit::AstMask::of(&[ast_visit::AstKind::AwaitExpression]))
        }

        fn visit_for_of_statement(
            &mut self,
            statement: &ForOfStatement<'a>,
        ) -> ast_visit::WalkControl {
            // `for await` suspends just like an explicit top-level await.
            // Include it in the async-module decision so the root compiler
            // context lowers its loop body with await support enabled.
            ast_visit::WalkControl::stop_if(statement.r#await)
        }

        fn visit_variable_declaration(
            &mut self,
            declaration: &VariableDeclaration<'a>,
        ) -> ast_visit::WalkControl {
            ast_visit::WalkControl::stop_if(
                declaration.kind == VariableDeclarationKind::AwaitUsing,
            )
        }
    }
    statements
        .iter()
        .any(|statement| ast_visit::visit_statement(&mut AwaitFinder, statement))
}

pub(super) fn static_module_bindings(
    declaration: &VariableDeclaration<'_>,
    bindings: &mut FxHashMap<String, Constant>,
) -> Option<Vec<String>> {
    let mut names = Vec::with_capacity(declaration.declarations.len());
    for declarator in &declaration.declarations {
        let BindingPattern::BindingIdentifier(identifier) = &declarator.id else {
            return None;
        };
        let value = match &declarator.init {
            Some(expression) => binding_time::expression(expression)?,
            None => Constant::Undefined,
        };
        let name = identifier.name.to_string();
        bindings.insert(name.clone(), value);
        names.push(name);
    }
    Some(names)
}

pub(super) fn module_export_name(name: &ModuleExportName<'_>) -> String {
    match name {
        ModuleExportName::IdentifierName(identifier) => identifier.name.to_string(),
        ModuleExportName::IdentifierReference(identifier) => identifier.name.to_string(),
        ModuleExportName::StringLiteral(literal) => literal.value.to_string(),
    }
}

/// The binding and name of a default-exported function declaration, or `None` for other default
/// exports.
fn default_function_export(
    export: &oxc_ast::ast::ExportDefaultDeclaration<'_>,
    module_name: &str,
) -> Option<(String, String)> {
    if let ExportDefaultDeclarationKind::FunctionDeclaration(function) = &export.declaration {
        default_export_binding(&export.declaration, module_name).map(|binding| {
            let name = function
                .id
                .as_ref()
                .map(|identifier| identifier.name.to_string())
                .unwrap_or_else(|| "default".into());
            (binding, name)
        })
    } else {
        None
    }
}

pub(super) fn module_hoisted_functions(
    statements: &[Statement<'_>],
    module_name: &str,
) -> Vec<(String, String)> {
    let mut functions = Vec::new();
    for statement in statements {
        let declaration = match statement {
            Statement::FunctionDeclaration(function) => function
                .id
                .as_ref()
                .map(|name| (name.name.to_string(), name.name.to_string())),
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => function
                    .id
                    .as_ref()
                    .map(|name| (name.name.to_string(), name.name.to_string())),
                _ => None,
            },
            Statement::ExportDefaultDeclaration(export) => {
                default_function_export(export, module_name)
            }
            _ => None,
        };
        if let Some(declaration) = declaration {
            functions.push(declaration);
        }
    }
    functions
}

pub(super) fn append_module_link_statement(
    statement: &Statement<'_>,
    module_name: &str,
    plan: &mut ModuleLinkPlan,
) -> Option<()> {
    match statement {
        Statement::ExportDeclaration(export) => {
            static_declaration_exports(&export.declaration, &mut plan.locals)?;
        }
        Statement::ExportDefaultDeclaration(export) => {
            plan.locals.push((
                default_export_binding(&export.declaration, module_name)?,
                "default".into(),
            ));
        }
        Statement::ExportNamedDeclaration(export) => push_local_exports(&export.specifiers, plan),
        Statement::ExportFromDeclaration(export) => {
            push_named_reexports(&export.specifiers, export.source.value.to_string(), plan);
        }
        Statement::ExportAllDeclaration(export) => {
            push_star_reexport(
                export.source.value.to_string(),
                export.exported.as_ref(),
                plan,
            );
        }
        _ => {}
    }
    Some(())
}

/// The local exports of `specifiers`: `export { local as exported }`.
fn push_local_exports(specifiers: &[ExportSpecifier<'_>], plan: &mut ModuleLinkPlan) {
    plan.locals.extend(specifiers.iter().map(|specifier| {
        (
            module_export_name(&specifier.local),
            module_export_name(&specifier.exported),
        )
    }));
}

/// The named re-exports of `specifiers` from `source`: `export { imported as exported } from`.
fn push_named_reexports(
    specifiers: &[ExportSpecifier<'_>],
    source: String,
    plan: &mut ModuleLinkPlan,
) {
    plan.reexports.extend(
        specifiers
            .iter()
            .map(|specifier| StaticModuleReexport::Named {
                source: source.clone(),
                imported: module_export_name(&specifier.local),
                exported: module_export_name(&specifier.exported),
            }),
    );
}

/// The re-export of all of `source`'s exports: `export * from` or `export * as exported from`.
fn push_star_reexport(
    source: String,
    exported: Option<&ModuleExportName<'_>>,
    plan: &mut ModuleLinkPlan,
) {
    plan.reexports.push(match exported {
        Some(name) => StaticModuleReexport::Namespace {
            source,
            exported: module_export_name(name),
        },
        None => StaticModuleReexport::Star { source },
    });
}

pub(super) fn default_export_binding(
    declaration: &ExportDefaultDeclarationKind<'_>,
    module_name: &str,
) -> Option<String> {
    match declaration {
        ExportDefaultDeclarationKind::FunctionDeclaration(function) => Some(
            function
                .id
                .as_ref()
                .map(|identifier| identifier.name.to_string())
                .unwrap_or_else(|| module_default_binding(module_name)),
        ),
        ExportDefaultDeclarationKind::ClassDeclaration(class) => Some(
            class
                .id
                .as_ref()
                .map(|identifier| identifier.name.to_string())
                .unwrap_or_else(|| module_default_binding(module_name)),
        ),
        declaration if declaration.as_expression().is_some() => {
            Some(module_default_binding(module_name))
        }
        _ => None,
    }
}

pub(super) fn same_module_path(module_name: &str, specifier: &str) -> bool {
    crate::module_identity::resolves_to(module_name, specifier)
}

pub(super) fn is_lexical_binding_declaration(kind: VariableDeclarationKind) -> bool {
    matches!(
        kind,
        VariableDeclarationKind::Let
            | VariableDeclarationKind::Const
            | VariableDeclarationKind::Using
            | VariableDeclarationKind::AwaitUsing
    )
}

pub(super) fn is_immutable_binding_declaration(kind: VariableDeclarationKind) -> bool {
    matches!(
        kind,
        VariableDeclarationKind::Const
            | VariableDeclarationKind::Using
            | VariableDeclarationKind::AwaitUsing
    )
}
