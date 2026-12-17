//! Node's static CJS export recognizers operate on syntax, never evaluated values.
#[cfg(feature = "source")]
use oxc_ast::ast::{
    Argument, AssignmentExpression, BindingPattern, CallExpression, Expression, ObjectExpression,
    ObjectProperty, ObjectPropertyKind, PropertyKey, PropertyKind, SimpleAssignmentTarget,
    SpreadElement, Statement, VariableDeclarator,
};
#[cfg(feature = "source")]
use oxc_ast_visit::{walk, Visit};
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
        let Ok(bytes) = std::fs::read(&resolved) else {
            continue;
        };
        if super::commonjs::source_kind_of_real_bytes(&resolved, &bytes).ok()
            != Some(quench_runtime::SourceKind::Script)
        {
            continue;
        }
        if let Ok(source) = std::str::from_utf8(&bytes) {
            collect(&resolved, source, resolver, visited, names);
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

/// `FileExports` of `source`. A strict image has no front end to parse a text with, so it
/// recognizes no exports.
fn file_exports(source: &str) -> FileExports {
    #[cfg(not(feature = "source"))]
    {
        let _ = source;
        FileExports::default()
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
        FileExports {
            names: exports.names.into_iter().collect(),
            reexports: exports.reexports.into_iter().collect(),
        }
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

    /// A call's export effect, by the callee's shape (`Object.defineProperty`, TypeScript's
    /// `__exportStar` and `__export`, Babel's `forEach`).
    fn record_call_export(&mut self, call: &CallExpression<'_>) {
        if callee_is(&call.callee, Some("Object"), "defineProperty") {
            self.define_property_export(call);
        } else if callee_is(&call.callee, None, "__exportStar") {
            self.export_star(call);
        } else if callee_is(&call.callee, None, "__export") && call.arguments.len() == 1 {
            // Older TypeScript's `__export(require("x"))`.
            if let Some(specifier) = call_argument(call, 0).and_then(require_specifier) {
                self.reexports.insert(specifier.to_owned());
            }
        } else if callee_is(&call.callee, None, "forEach") {
            self.babel_key_reexport(&call.callee);
        }
    }

    /// `Object.defineProperty(exports, "name", { enumerable: true, get() {...} })`.
    fn define_property_export(&mut self, call: &CallExpression<'_>) {
        if let (
            Some(target),
            Some(Expression::StringLiteral(name)),
            Some(Expression::ObjectExpression(descriptor)),
        ) = (
            call_argument(call, 0),
            call_argument(call, 1),
            call_argument(call, DESCRIPTOR_ARGUMENT),
        ) {
            if exported_object(target) && exporting_descriptor(descriptor) {
                self.names.insert(name.value.to_string());
            }
        }
    }

    /// TypeScript's `__exportStar(require("x"), exports)`, also via `tslib.`.
    fn export_star(&mut self, call: &CallExpression<'_>) {
        if let (Some(specifier), Some(target)) = (
            call_argument(call, 0).and_then(require_specifier),
            call_argument(call, 1),
        ) {
            if exported_object(target) {
                self.reexports.insert(specifier.to_owned());
            }
        }
    }

    /// The export effect of an assignment to `target`, a `module.exports` or `exports` member.
    fn record_assigned_export(&mut self, target: &SimpleAssignmentTarget<'_>) {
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
    }

    /// What `module.exports = value` exports: a required module's re-export, and the names of
    /// an object literal's properties.
    fn record_module_exports(&mut self, value: &Expression<'_>) {
        if let Some(specifier) = require_specifier(value) {
            self.reexports.insert(specifier.to_owned());
        }
        if let Expression::ObjectExpression(object) = value {
            self.object_exports(object);
        }
    }

    /// Names survive when a later token ends Node's lexical recognition. In particular,
    /// `re: internal.re` contributes `re`, but prevents discovery of subsequent properties.
    fn object_exports(&mut self, object: &ObjectExpression<'_>) {
        for property in &object.properties {
            let continues = match property {
                ObjectPropertyKind::ObjectProperty(property) => self.property_export(property),
                ObjectPropertyKind::SpreadProperty(spread) => self.spread_export(spread),
            };
            if !continues {
                break;
            }
        }
    }

    /// Whether the object literal's recognition continues past a spread property: it does for
    /// an identifier or a required module, which Node reads as re-exports.
    fn spread_export(&mut self, spread: &SpreadElement<'_>) -> bool {
        if let Expression::Identifier(_) = &spread.argument {
            let raw = spread.argument.span().source_text(self.source);
            if identifier_prefix(raw) == Some(raw) {
                return true;
            }
        }
        if let Some(specifier) = require_specifier(&spread.argument) {
            self.reexports.insert(specifier.to_owned());
            return true;
        }
        false
    }

    /// Whether the object literal's recognition continues past `property`.
    fn property_export(&mut self, property: &ObjectProperty<'_>) -> bool {
        if property.computed || property.kind == PropertyKind::Get {
            return false;
        }
        if property.method || property.kind == PropertyKind::Set {
            if let Some(name) = identifier_prefix(property.span.source_text(self.source)) {
                self.names.insert(name.to_owned());
            }
            return false;
        }
        self.value_property_export(property)
    }

    /// A `key: value` property: its key is exported, and recognition goes on only when the value
    /// is read whole.
    fn value_property_export(&mut self, property: &ObjectProperty<'_>) -> bool {
        let name = match &property.key {
            PropertyKey::StaticIdentifier(name) => name.name.as_str(),
            PropertyKey::StringLiteral(name) => name.value.as_str(),
            _ => return false,
        };
        let raw = property.value.span().source_text(self.source);
        let Some(prefix) = identifier_prefix(raw) else {
            return false;
        };
        self.names.insert(name.to_owned());
        let ends_here = !property.shorthand
            && (prefix.len() != raw.len()
                || !matches!(
                    self.source
                        .as_bytes()
                        .get(property.value.span().end as usize),
                    Some(b',' | b'}')
                ));
        !ends_here
    }
}

/// The argument position of a `defineProperty` call's descriptor.
#[cfg(feature = "source")]
const DESCRIPTOR_ARGUMENT: usize = 2;

/// The `index`th argument of `call`, when it is an expression.
#[cfg(feature = "source")]
fn call_argument<'c, 'a>(call: &'c CallExpression<'a>, index: usize) -> Option<&'c Expression<'a>> {
    call.arguments.get(index).and_then(Argument::as_expression)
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
        self.record_call_export(call);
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
        if assignment.operator.is_assign() {
            if let Some(target) = assignment.left.as_simple_assignment_target() {
                self.record_assigned_export(target);
                if is_module_exports(target) {
                    self.record_module_exports(&assignment.right);
                }
            }
        }
        walk::walk_assignment_expression(self, assignment);
    }
}
