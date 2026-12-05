//! The declared kind, name and span of a type-level or ambient declaration.
use super::*;

/// The kind, name and span of a type-level or ambient declaration, None for any other declaration.
pub(super) fn declared_kind<'d>(
    declaration: &'d Declaration<'_>,
) -> Option<(DeclaredKind, Option<&'d str>, Span)> {
    Some(match declaration {
        Declaration::TSTypeAliasDeclaration(alias) => (
            DeclaredKind::TypeAlias,
            Some(alias.id.name.as_str()),
            alias.span,
        ),
        Declaration::TSInterfaceDeclaration(interface) => (
            DeclaredKind::Interface,
            Some(interface.id.name.as_str()),
            interface.span,
        ),
        Declaration::TSGlobalDeclaration(global) => (DeclaredKind::Ambient, None, global.span),
        Declaration::TSExternalModuleDeclaration(module) => (
            DeclaredKind::Ambient,
            Some(module.id.value.as_str()),
            module.span,
        ),
        Declaration::VariableDeclaration(variables) if variables.declare => {
            (DeclaredKind::Ambient, None, variables.span)
        }
        _ => return ambient_kind(declaration),
    })
}

/// The kind, name and span of an ambient function, class, enum, namespace or import-type alias.
pub(super) fn ambient_kind<'d>(
    declaration: &'d Declaration<'_>,
) -> Option<(DeclaredKind, Option<&'d str>, Span)> {
    ambient_callable_or_enum_kind(declaration)
        .or_else(|| ambient_namespace_or_alias_kind(declaration))
}

/// The kind, name and span of an ambient function, class or enum.
pub(super) fn ambient_callable_or_enum_kind<'d>(
    declaration: &'d Declaration<'_>,
) -> Option<(DeclaredKind, Option<&'d str>, Span)> {
    Some(match declaration {
        Declaration::FunctionDeclaration(function)
            if function.declare || function.body.is_none() =>
        {
            (
                DeclaredKind::FunctionSignature,
                function.id.as_ref().map(|id| id.name.as_str()),
                function.span,
            )
        }
        Declaration::ClassDeclaration(class) if class.declare => (
            DeclaredKind::Ambient,
            class.id.as_ref().map(|id| id.name.as_str()),
            class.span,
        ),
        Declaration::TSEnumDeclaration(enumeration) if enumeration.declare => (
            DeclaredKind::Ambient,
            Some(enumeration.id.name.as_str()),
            enumeration.span,
        ),
        _ => return None,
    })
}

/// The kind, name and span of an ambient namespace or an import-type alias.
pub(super) fn ambient_namespace_or_alias_kind<'d>(
    declaration: &'d Declaration<'_>,
) -> Option<(DeclaredKind, Option<&'d str>, Span)> {
    Some(match declaration {
        Declaration::TSNamespaceDeclaration(namespace)
            if namespace.declare || !namespace_instantiated(namespace) =>
        {
            (
                DeclaredKind::Namespace,
                Some(namespace.id.name.as_str()),
                namespace.span,
            )
        }
        Declaration::TSImportEqualsDeclaration(alias) if alias.import_kind.is_type() => (
            DeclaredKind::ModuleType,
            Some(alias.id.name.as_str()),
            alias.span,
        ),
        _ => return None,
    })
}
