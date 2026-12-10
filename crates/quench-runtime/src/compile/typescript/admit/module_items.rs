//! Admission of a module's imports and exports: type-only ones leave no statement, the rest
//! keep their run-time meaning, and `import x = …` and `export =` become their statements.
use super::*;

impl<'a> Admit<'a, '_> {
    /// Whether a whole import or export is type-only (`import type`, `export type`): it is
    /// declared as a module type and leaves no statement.
    #[inline]
    pub(super) fn type_only(&mut self, kind: ImportOrExportKind, span: Span) -> bool {
        if kind.is_type() {
            self.declare(DeclaredKind::ModuleType, None, span);
        }
        kind.is_type()
    }

    pub(super) fn import(
        &mut self,
        mut import: ArenaBox<'a, ImportDeclaration<'a>>,
    ) -> Vec<Produced<'a>> {
        if self.type_only(import.import_kind, import.span) {
            return Vec::new();
        }
        // An import whose names were all types keeps its evaluation edge.
        if let Some(specifiers) = &mut import.specifiers {
            let declared = &mut *self.declarations;
            specifiers.retain(|specifier| match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(named)
                    if named.import_kind.is_type() =>
                {
                    declared.declare(
                        DeclaredKind::ModuleType,
                        Some(named.local.name.as_str()),
                        named.span,
                    );
                    false
                }
                _ => true,
            });
        }
        vec![(Statement::ImportDeclaration(import), true)]
    }

    pub(super) fn export_list(
        &mut self,
        mut export: ArenaBox<'a, ExportNamedDeclaration<'a>>,
    ) -> Vec<Produced<'a>> {
        if self.type_only(export.export_kind, export.span) {
            return Vec::new();
        }
        strip_type_only_exports(self.declarations, &mut export.specifiers);
        vec![(Statement::ExportNamedDeclaration(export), true)]
    }

    pub(super) fn export_from(
        &mut self,
        mut export: ArenaBox<'a, ExportFromDeclaration<'a>>,
    ) -> Vec<Produced<'a>> {
        if self.type_only(export.export_kind, export.span) {
            return Vec::new();
        }
        strip_type_only_exports(self.declarations, &mut export.specifiers);
        vec![(Statement::ExportFromDeclaration(export), true)]
    }

    pub(super) fn export_default(
        &mut self,
        export: ArenaBox<'a, ExportDefaultDeclaration<'a>>,
    ) -> Vec<Produced<'a>> {
        let signature = match &export.declaration {
            ExportDefaultDeclarationKind::TSInterfaceDeclaration(interface) => {
                Some((DeclaredKind::Interface, interface.span))
            }
            ExportDefaultDeclarationKind::FunctionDeclaration(function)
                if function.body.is_none() =>
            {
                Some((DeclaredKind::FunctionSignature, function.span))
            }
            _ => None,
        };
        if let Some((kind, span)) = signature {
            self.declare(kind, Some("default"), span);
            return Vec::new();
        }
        let mut export = export;
        if let ExportDefaultDeclarationKind::ClassDeclaration(_) = &export.declaration {
            if let Some(produced) = self.decorated_default_class(&mut export) {
                return produced;
            }
        }
        vec![(Statement::ExportDefaultDeclaration(export), false)]
    }

    /// The produced statements of a decorated `export default class`, or `None` with the class put back in `export`.
    pub(super) fn decorated_default_class(
        &mut self,
        export: &mut ArenaBox<'a, ExportDefaultDeclaration<'a>>,
    ) -> Option<Vec<Produced<'a>>> {
        let ExportDefaultDeclarationKind::ClassDeclaration(class) =
            export.declaration.take_in(&self.allocator)
        else {
            unreachable!()
        };
        match self.decorated_class(class, export.span, Export::None) {
            Ok((name, mut produced)) => {
                produced.push((
                    module_ast::export_default_name(self.allocator, &name, export.span),
                    true,
                ));
                Some(produced)
            }
            Err(class) => {
                export.declaration = ExportDefaultDeclarationKind::ClassDeclaration(class);
                None
            }
        }
    }

    /// `export { T }` of a name that denotes only a type exports nothing at run time.
    pub(super) fn drop_type_exports(&mut self, body: &mut ArenaVec<'a, Statement<'a>>) {
        if self.type_names.is_empty() {
            return;
        }
        for statement in body.iter_mut() {
            let Statement::ExportNamedDeclaration(export) = statement else {
                continue;
            };
            let names = &self.type_names;
            let declared = &mut *self.declarations;
            export.specifiers.retain(|specifier| {
                let local = specifier.local.name();
                if !names.contains(local.as_ref()) {
                    return true;
                }
                declared.declare(DeclaredKind::ModuleType, Some(&local), specifier.span);
                false
            });
        }
    }

    /// `import x = require("m")` / `import x = A.B`: a binding to that value.
    pub(super) fn import_equals(
        &mut self,
        alias: ArenaBox<'a, TSImportEqualsDeclaration<'a>>,
        span: Span,
        how: Export<'_>,
    ) -> Vec<Produced<'a>> {
        let statement =
            module_ast::import_equals(self.allocator, alias.unbox(), how, self.lexical, span);
        vec![(statement, true)]
    }
}
