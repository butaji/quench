//! Node's static CJS export recognizers operate on syntax, never evaluated values.
#[cfg(feature = "source")]
use oxc_ast::ast::{
    AssignmentExpression, BindingPattern, CallExpression, Expression, ObjectExpression,
    ObjectPropertyKind, PropertyKey, PropertyKind, SimpleAssignmentTarget, Statement,
    VariableDeclarator,
};
#[cfg(feature = "source")]
use oxc_ast_visit::{Visit, walk};
#[cfg(feature = "source")]
use oxc_span::GetSpan;
#[cfg(feature = "source")]
use std::collections::BTreeSet;
use std::path::Path;

#[cfg(not(feature = "source"))]
pub(super) fn names(_: &Path, _: &str) -> Vec<String> {
    Vec::new()
}

#[cfg(feature = "source")]
pub(super) fn names(path: &Path, source: &str) -> Vec<String> {
    let mut names = BTreeSet::new();
    super::commonjs::with_commonjs_resolver(|resolver| {
        collect(path, source, resolver, &mut BTreeSet::new(), &mut names);
    });
    names.remove("default");
    names.remove("module.exports");
    names.into_iter().collect()
}

/// A CommonJS source's export and re-export names, as Node's `cjs-module-lexer` binding
/// reports them (`file_exports`).
pub(crate) fn parse(source: &str) -> (Vec<String>, Vec<String>) {
    let FileExports { names, reexports } = file_exports(source);
    (names, reexports)
}

#[cfg(feature = "source")]
fn collect(
    path: &Path,
    source: &str,
    resolver: &oxc_resolver::Resolver,
    visited: &mut BTreeSet<std::path::PathBuf>,
    names: &mut BTreeSet<String>,
) {
    let Ok(_guard) = quench_stack::StackGuard::enter() else {
        return;
    };
    if !visited.insert(path.to_path_buf()) {
        return;
    }
    let exports = file_exports(source);
    names.extend(exports.names);
    for specifier in exports.reexports {
        let Some(base) = path.parent() else {
            continue;
        };
        let Ok(resolution) =
            super::commonjs::resolve_kept(resolver, |resolver| resolver.resolve(base, &specifier))
        else {
            continue;
        };
        let resolved = resolution.full_path();
        let resolved = std::fs::canonicalize(&resolved).unwrap_or(resolved);
        if super::source_kind(&resolved).ok() != Some(quench_runtime::SourceKind::Script) {
            continue;
        }
        if let Ok(source) = std::fs::read_to_string(&resolved) {
            collect(&resolved, &source, resolver, visited, names);
        }
    }
}
/// What the static recognizers read from one file's text, as cjs-module-lexer returns it:
/// the names it exports and the specifiers it re-exports, each in order.
#[derive(Default)]
struct FileExports {
    names: Vec<String>,
    reexports: Vec<String>,
}

/// The compile-cache name a file's `FileExports` is kept under, keyed by its exact text.
const FILE_EXPORTS_NAME: &str = "\0quench:commonjs-exports";

/// `FileExports` of `source`, kept across runs: an ES module importing a CommonJS package
/// otherwise parsed each of its files on every run.
fn file_exports(source: &str) -> FileExports {
    let entry = super::commonjs::text_facts_cache().entry(FILE_EXPORTS_NAME, &[source]);
    if let Some(found) = entry
        .as_ref()
        .and_then(|entry| entry.load())
        .and_then(|bytes| FileExports::decode(bytes.as_ref().as_ref()))
    {
        return found;
    }
    // A strict image carries facts its build wrote; without the front end it cannot parse
    // text it did not see. (`parse` of a text the build kept still reads its cache entry.)
    #[cfg(not(feature = "source"))]
    {
        let _ = (&entry, source);
        return FileExports::default();
    }
    #[cfg(feature = "source")]
    {
        let allocator = oxc_allocator::Allocator::default();
        let parsed =
            oxc_parser::Parser::new(&allocator, source, oxc_span::SourceType::cjs()).parse();
        let mut exports = Exports {
            source,
            names: BTreeSet::new(),
            reexports: BTreeSet::new(),
            required: std::collections::BTreeMap::new(),
        };
        exports.visit_program(&parsed.program);
        let found = FileExports {
            names: exports.names.into_iter().collect(),
            reexports: exports.reexports.into_iter().collect(),
        };
        if let Some(entry) = entry {
            entry.store(&found.encode());
        }
        found
    }
}

impl FileExports {
    /// Each list as its length, then each string as its byte length and bytes (u32 LE).
    #[cfg(feature = "source")]
    fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for list in [&self.names, &self.reexports] {
            bytes.extend_from_slice(&(list.len() as u32).to_le_bytes());
            for text in list {
                bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
                bytes.extend_from_slice(text.as_bytes());
            }
        }
        bytes
    }

    fn decode(mut bytes: &[u8]) -> Option<Self> {
        let number = |bytes: &mut &[u8]| -> Option<usize> {
            let (head, rest) = bytes.split_first_chunk::<{ size_of::<u32>() }>()?;
            *bytes = rest;
            usize::try_from(u32::from_le_bytes(*head)).ok()
        };
        let list = |bytes: &mut &[u8]| -> Option<Vec<String>> {
            let count = number(bytes)?;
            (0..count)
                .map(|_| {
                    let length = number(bytes)?;
                    let (text, rest) = bytes.split_at_checked(length)?;
                    *bytes = rest;
                    String::from_utf8(text.to_vec()).ok()
                })
                .collect()
        };
        let names = list(&mut bytes)?;
        let reexports = list(&mut bytes)?;
        bytes.is_empty().then_some(Self { names, reexports })
    }
}

#[cfg(feature = "source")]
struct Exports<'s> {
    source: &'s str,
    names: BTreeSet<String>,
    reexports: BTreeSet<String>,
    /// `var _x = require("x")` bindings, for Babel's `Object.keys(_x).forEach` re-export.
    required: std::collections::BTreeMap<String, String>,
}
/// `callee` names `object.property` or, with no object, the bare `property`.
#[cfg(feature = "source")]
fn callee_is(callee: &Expression<'_>, object: Option<&str>, property: &str) -> bool {
    match (callee, object) {
        (Expression::StaticMemberExpression(member), Some(object)) => {
            identifier(&member.object, object) && member.property.name == property
        }
        (Expression::StaticMemberExpression(member), None) => member.property.name == property,
        (Expression::Identifier(_), None) => identifier(callee, property),
        _ => false,
    }
}
/// The descriptor shapes cjs-module-lexer accepts: a `value`, or an enumerable getter.
#[cfg(feature = "source")]
fn exporting_descriptor(object: &ObjectExpression<'_>) -> bool {
    let value = |name: &str| {
        object
            .properties
            .iter()
            .find_map(|property| match property {
                ObjectPropertyKind::ObjectProperty(property)
                    if property.key.static_name().as_deref() == Some(name) =>
                {
                    Some(&property.value)
                }
                _ => None,
            })
    };
    value("value").is_some()
        || value("get").is_some()
            && matches!(value("enumerable"), Some(Expression::BooleanLiteral(flag)) if flag.value)
}
#[cfg(feature = "source")]
fn identifier(expression: &Expression<'_>, expected: &str) -> bool {
    matches!(expression, Expression::Identifier(reference) if reference.name == expected)
}
#[cfg(feature = "source")]
fn exported_object(expression: &Expression<'_>) -> bool {
    identifier(expression, "exports")
        || matches!(expression,
        Expression::StaticMemberExpression(member) if identifier(&member.object, "module") && member.property.name == "exports")
}
#[cfg(feature = "source")]
fn is_module_exports(target: &SimpleAssignmentTarget<'_>) -> bool {
    matches!(target, SimpleAssignmentTarget::StaticMemberExpression(member)
        if identifier(&member.object, "module") && member.property.name == "exports")
}
#[cfg(feature = "source")]
fn require_specifier<'e>(expression: &'e Expression<'_>) -> Option<&'e str> {
    let Expression::CallExpression(call) = expression else {
        return None;
    };
    if !identifier(&call.callee, "require") || call.arguments.len() != 1 {
        return None;
    }
    match call.arguments[0].as_expression()? {
        Expression::StringLiteral(specifier) => Some(specifier.value.as_str()),
        _ => None,
    }
}
// Node recognizes an identifier prefix, even when the complete expression is
// more complex. OXC remains the authority for the surrounding syntax and spans.
#[cfg(feature = "source")]
fn identifier_prefix(source: &str) -> Option<&str> {
    let mut chars = source.char_indices();
    let (_, first) = chars.next()?;
    if !oxc_syntax::identifier::is_identifier_start(first) {
        return None;
    }
    let end = chars
        .find(|(_, ch)| !oxc_syntax::identifier::is_identifier_part(*ch))
        .map_or(source.len(), |(offset, _)| offset);
    Some(&source[..end])
}
#[cfg(feature = "source")]
impl Exports<'_> {
    /// Babel's `Object.keys(_x).forEach(function (key) { ... exports[key] = _x[key] })`, where
    /// `callee` is the `forEach` member: re-exports the module `_x` requires.
    fn babel_key_reexport(&mut self, callee: &Expression<'_>) {
        if let Expression::StaticMemberExpression(member) = callee {
            if let Expression::CallExpression(keys) = &member.object {
                if callee_is(&keys.callee, Some("Object"), "keys") {
                    if let Some(Expression::Identifier(module)) = keys
                        .arguments
                        .first()
                        .and_then(|argument| argument.as_expression())
                    {
                        if let Some(specifier) = self.required.get(module.name.as_str()) {
                            self.reexports.insert(specifier.clone());
                        }
                    }
                }
            }
        }
    }
}

#[cfg(feature = "source")]
impl<'a> Visit<'a> for Exports<'_> {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(binding), Some(init)) =
            (&declarator.id, &declarator.init)
        {
            let specifier = require_specifier(init).or_else(|| match init {
                // `_interopRequireWildcard(require("x"))` and similar helpers.
                Expression::CallExpression(call) if call.arguments.len() == 1 => {
                    require_specifier(call.arguments[0].as_expression()?)
                }
                _ => None,
            });
            if let Some(specifier) = specifier {
                self.required
                    .insert(binding.name.to_string(), specifier.to_owned());
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let argument = |index: usize| {
            call.arguments
                .get(index)
                .and_then(|argument| argument.as_expression())
        };
        if callee_is(&call.callee, Some("Object"), "defineProperty") {
            // `Object.defineProperty(exports, "name", { enumerable: true, get() {...} })`.
            if let (
                Some(target),
                Some(Expression::StringLiteral(name)),
                Some(Expression::ObjectExpression(descriptor)),
            ) = (argument(0), argument(1), argument(2))
            {
                if exported_object(target) && exporting_descriptor(descriptor) {
                    self.names.insert(name.value.to_string());
                }
            }
        } else if callee_is(&call.callee, None, "__exportStar") {
            // TypeScript's `__exportStar(require("x"), exports)`, also via `tslib.`.
            if let (Some(specifier), Some(target)) =
                (argument(0).and_then(require_specifier), argument(1))
            {
                if exported_object(target) {
                    self.reexports.insert(specifier.to_owned());
                }
            }
        } else if callee_is(&call.callee, None, "__export") && call.arguments.len() == 1 {
            // Older TypeScript's `__export(require("x"))`.
            if let Some(specifier) = argument(0).and_then(require_specifier) {
                self.reexports.insert(specifier.to_owned());
            }
        } else if callee_is(&call.callee, None, "forEach") {
            self.babel_key_reexport(&call.callee);
        }
        walk::walk_call_expression(self, call);
    }
    fn visit_statement(&mut self, statement: &Statement<'a>) {
        let Ok(_guard) = quench_stack::StackGuard::enter() else {
            return;
        };
        walk::walk_statement(self, statement);
    }
    fn visit_expression(&mut self, expression: &Expression<'a>) {
        let Ok(_guard) = quench_stack::StackGuard::enter() else {
            return;
        };
        walk::walk_expression(self, expression);
    }
    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if !assignment.operator.is_assign() {
            walk::walk_assignment_expression(self, assignment);
            return;
        }
        if let Some(target) = assignment.left.as_simple_assignment_target() {
            match target {
                SimpleAssignmentTarget::StaticMemberExpression(member)
                    if exported_object(&member.object) =>
                {
                    self.names.insert(member.property.name.to_string());
                }
                SimpleAssignmentTarget::ComputedMemberExpression(member)
                    if exported_object(&member.object) =>
                {
                    if let Expression::StringLiteral(name) = &member.expression {
                        self.names.insert(name.value.to_string());
                    }
                }
                _ => {}
            }
            if is_module_exports(target) {
                if let Some(specifier) = require_specifier(&assignment.right) {
                    self.reexports.insert(specifier.to_owned());
                }
                if let Expression::ObjectExpression(object) = &assignment.right {
                    // Names survive when a later token ends Node's lexical
                    // recognition. In particular, `re: internal.re` contributes
                    // `re`, but prevents discovery of subsequent properties.
                    for property in &object.properties {
                        let ObjectPropertyKind::ObjectProperty(property) = property else {
                            if let ObjectPropertyKind::SpreadProperty(spread) = property {
                                if let Expression::Identifier(_) = &spread.argument {
                                    let raw = spread.argument.span().source_text(self.source);
                                    if identifier_prefix(raw) == Some(raw) {
                                        continue;
                                    }
                                }
                                if let Some(specifier) = require_specifier(&spread.argument) {
                                    self.reexports.insert(specifier.to_owned());
                                    continue;
                                }
                            }
                            break;
                        };
                        if property.computed || property.kind == PropertyKind::Get {
                            break;
                        }
                        if property.method || property.kind == PropertyKind::Set {
                            if let Some(name) =
                                identifier_prefix(property.span.source_text(self.source))
                            {
                                self.names.insert(name.to_owned());
                            }
                            break;
                        }
                        let name = match &property.key {
                            PropertyKey::StaticIdentifier(name) => name.name.as_str(),
                            PropertyKey::StringLiteral(name) => name.value.as_str(),
                            _ => break,
                        };
                        let raw = property.value.span().source_text(self.source);
                        let Some(prefix) = identifier_prefix(raw) else {
                            break;
                        };
                        self.names.insert(name.to_owned());
                        if !property.shorthand
                            && (prefix.len() != raw.len()
                                || !matches!(
                                    self.source
                                        .as_bytes()
                                        .get(property.value.span().end as usize),
                                    Some(b',' | b'}')
                                ))
                        {
                            break;
                        }
                    }
                }
            }
        }
        walk::walk_assignment_expression(self, assignment);
    }
}
