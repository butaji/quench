//! Possible Node loader origins. These facts archive dependencies; they never
//! replace calls or establish a runtime function's identity from a TS type.
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_syntax::{operator::LogicalOperator, symbol::SymbolId};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
// Every tracked origin denotes an object/function: always truthy and non-null.
enum Origin {
    ModuleNamespace,
    ModuleRecord,
    Factory,
    RequireCurrent,
    RequireMethod,
    RequireUnknown,
}
impl Origin {
    /// Whether the value is a `require` function.
    fn is_require(&self) -> bool {
        matches!(
            self,
            Origin::RequireCurrent | Origin::RequireMethod | Origin::RequireUnknown
        )
    }
}
type Origins = BTreeSet<Origin>;
#[derive(Clone, Copy)]
enum Member {
    CreateRequire,
    Constructor,
    Require,
}
#[derive(Clone, Copy)]
enum Input {
    CurrentModuleBase,
    ModuleBuiltin,
    Other,
}
enum Flow {
    Binding(SymbolId, u32),
    Root(Origin, u32),
    Member(Box<Flow>, Member),
    Call(Box<Flow>, Input),
    Join(Box<Flow>, Box<Flow>),
    And(Box<Flow>, Option<Box<Flow>>),
}
struct Constraint {
    binding: SymbolId,
    value: Flow,
}

pub(super) struct LoaderBindings<'s> {
    scoping: &'s Scoping,
    commonjs: bool,
    current_file: &'s Path,
    origins: BTreeMap<SymbolId, Origins>,
    constraints: Vec<Constraint>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Base {
    Current,
    Unknown,
}
pub(super) struct RequireCall<'b, 'a> {
    pub arguments: &'b [Argument<'a>],
    pub base: Base,
    pub resolve_only: bool,
    pub reference: Option<u32>,
}

impl<'s> LoaderBindings<'s> {
    pub fn discover(program: &Program<'_>, scoping: &'s Scoping, current_file: &'s Path) -> Self {
        let mut result = Self {
            scoping,
            commonjs: program.source_type.is_script(),
            current_file,
            origins: BTreeMap::new(),
            constraints: Vec::new(),
        };
        result.import_origins(program);
        result.visit_program(program);
        result.propagate();
        result
    }

    /// The origins of the bindings the `module` builtin's imports make.
    fn import_origins(&mut self, program: &Program<'_>) {
        for statement in &program.body {
            let Statement::ImportDeclaration(import) = statement else {
                continue;
            };
            if !matches!(import.source.value.as_str(), "module" | "node:module") {
                continue;
            }
            for (local, origin) in import.specifiers.iter().flatten().filter_map(import_origin) {
                if let Some(symbol) = local.symbol_id.get() {
                    self.origins.entry(symbol).or_default().insert(origin);
                }
            }
        }
    }

    /// Evaluates the constraints to a fixpoint. The lattice is the finite set of origins per
    /// lexical binding: a constraint is revisited only when a binding it reads gains an origin,
    /// so there is no pass cap.
    fn propagate(&mut self) {
        let mut users = BTreeMap::<SymbolId, BTreeSet<usize>>::new();
        for (index, constraint) in self.constraints.iter().enumerate() {
            constraint.value.bindings(&mut |binding| {
                users.entry(binding).or_default().insert(index);
            });
        }
        let mut pending = (0..self.constraints.len()).collect::<BTreeSet<_>>();
        while let Some(index) = pending.pop_first() {
            let constraint = &self.constraints[index];
            let values = self.evaluate(&constraint.value);
            if values.is_empty() {
                continue;
            }
            let target = self.origins.entry(constraint.binding).or_default();
            let previous = target.len();
            target.extend(values);
            if target.len() != previous {
                pending.extend(
                    users
                        .get(&constraint.binding)
                        .into_iter()
                        .flatten()
                        .copied(),
                );
            }
        }
    }

    fn symbol(&self, name: &IdentifierReference<'_>) -> Option<Option<SymbolId>> {
        let reference = self.scoping.get_reference(name.reference_id.get()?);
        (reference.is_value() && !reference.flags().is_value_as_type())
            .then_some(reference.symbol_id())
    }

    fn expression(&self, expression: &Expression<'_>) -> Option<Flow> {
        match expression.get_inner_expression() {
            Expression::Identifier(name) => self.identifier_flow(name),
            Expression::StaticMemberExpression(member) => Some(Flow::Member(
                Box::new(self.expression(&member.object)?),
                member_of(member.property.name.as_str())?,
            )),
            Expression::CallExpression(call) => Some(Flow::Call(
                Box::new(self.expression(&call.callee)?),
                self.call_input(&call.arguments),
            )),
            Expression::LogicalExpression(value) => self.logical_flow(value),
            Expression::ConditionalExpression(value) => Self::join(
                self.expression(&value.consequent),
                self.expression(&value.alternate),
            ),
            _ => None,
        }
    }

    fn identifier_flow(&self, name: &IdentifierReference<'_>) -> Option<Flow> {
        match self.symbol(name)? {
            Some(symbol) => Some(Flow::Binding(symbol, name.span.start)),
            None => {
                let origin = match (self.commonjs, name.name.as_str()) {
                    (true, "require") => Origin::RequireCurrent,
                    (true, "module") => Origin::ModuleRecord,
                    _ => return None,
                };
                Some(Flow::Root(origin, name.span.start))
            }
        }
    }

    /// What a call's single argument says about the module it names.
    fn call_input(&self, arguments: &[Argument<'_>]) -> Input {
        let [argument] = arguments else {
            return Input::Other;
        };
        match argument
            .as_expression()
            .map(Expression::get_inner_expression)
        {
            Some(Expression::StaticMemberExpression(member))
                if member.property.name == "url"
                    && matches!(
                        member.object.get_inner_expression(),
                        Expression::ImportMeta(_)
                    ) =>
            {
                Input::CurrentModuleBase
            }
            Some(Expression::StringLiteral(value))
                if matches!(value.value.as_str(), "module" | "node:module") =>
            {
                Input::ModuleBuiltin
            }
            Some(Expression::StringLiteral(value))
                if self.is_current_file(value.value.as_str()) =>
            {
                Input::CurrentModuleBase
            }
            _ => Input::Other,
        }
    }

    fn logical_flow(&self, value: &LogicalExpression<'_>) -> Option<Flow> {
        let left = self.expression(&value.left);
        let right = self.expression(&value.right);
        if value.operator != LogicalOperator::And {
            return Self::join(left, right);
        }
        // A tracked origin on the left is truthy, so only the right
        // can supply the resulting loader. Keep guard uses for the
        // passive-reference projection even when the result is unknown.
        match left {
            Some(left) => Some(Flow::And(Box::new(left), right.map(Box::new))),
            None => right,
        }
    }

    fn is_current_file(&self, value: &str) -> bool {
        Path::new(value) == self.current_file
            || url::Url::parse(value)
                .ok()
                .and_then(|url| url.to_file_path().ok())
                .is_some_and(|path| path == self.current_file)
    }

    fn join(left: Option<Flow>, right: Option<Flow>) -> Option<Flow> {
        match (left, right) {
            (Some(left), Some(right)) => Some(Flow::Join(Box::new(left), Box::new(right))),
            (one, None) | (None, one) => one,
        }
    }

    fn evaluate(&self, value: &Flow) -> Origins {
        match value {
            Flow::Binding(symbol, _) => self.origins.get(symbol).cloned().unwrap_or_default(),
            Flow::Root(origin, _) => BTreeSet::from([*origin]),
            Flow::And(_, right) => right
                .as_ref()
                .map(|right| self.evaluate(right))
                .unwrap_or_default(),
            Flow::Join(left, right) => {
                let mut values = self.evaluate(left);
                values.extend(self.evaluate(right));
                values
            }
            Flow::Member(object, member) => self
                .evaluate(object)
                .into_iter()
                .filter_map(|origin| member_origin(origin, member))
                .collect(),
            Flow::Call(callee, input) => self
                .evaluate(callee)
                .into_iter()
                .filter_map(|origin| call_origin(origin, input))
                .collect(),
        }
    }

    fn values(&self, expression: &Expression<'_>) -> Origins {
        self.expression(expression)
            .map(|value| self.evaluate(&value))
            .unwrap_or_default()
    }

    pub fn is_require_reference(&self, name: &IdentifierReference<'_>) -> bool {
        let Some(reference) = name.reference_id.get() else {
            return false;
        };
        if !self.scoping.get_reference(reference).is_read() {
            return false;
        }
        let values = match self.symbol(name) {
            Some(Some(symbol)) => self.origins.get(&symbol).cloned().unwrap_or_default(),
            Some(None) if self.commonjs && name.name == "require" => {
                BTreeSet::from([Origin::RequireCurrent])
            }
            _ => return false,
        };
        values.iter().any(|value| value.is_require())
    }

    pub fn transfers(&self) -> BTreeSet<u32> {
        let mut positions = BTreeSet::new();
        for constraint in &self.constraints {
            self.transfer_positions(&constraint.value, &mut positions);
        }
        positions
    }

    fn transfer_positions(&self, value: &Flow, positions: &mut BTreeSet<u32>) {
        match value {
            Flow::Root(Origin::RequireCurrent, offset) => {
                positions.insert(*offset);
            }
            Flow::Binding(_, offset)
                if self.evaluate(value).iter().any(|value| value.is_require()) =>
            {
                positions.insert(*offset);
            }
            Flow::Join(left, right) => {
                self.transfer_positions(left, positions);
                self.transfer_positions(right, positions);
            }
            Flow::And(left, right) => {
                self.transfer_positions(left, positions);
                if let Some(right) = right {
                    self.transfer_positions(right, positions);
                }
            }
            Flow::Member(object, _) => self.transfer_positions(object, positions),
            _ => {}
        }
    }

    pub fn require_call<'b, 'a>(
        &self,
        call: &'b CallExpression<'a>,
    ) -> Option<RequireCall<'b, 'a>> {
        let invocation = Invocation::of(call);
        let reference = match invocation.expression {
            Expression::Identifier(name) => Some(name.span.start),
            _ => None,
        };
        Some(RequireCall {
            arguments: invocation.arguments,
            base: self.base(&invocation)?,
            resolve_only: invocation.resolve_only,
            reference,
        })
    }

    /// The base of the loader values the invoked expression may hold: unknown as soon as one is.
    fn base(&self, invocation: &Invocation<'_, '_>) -> Option<Base> {
        let mut base = None;
        for value in self.values(invocation.expression) {
            let candidate = match value {
                Origin::RequireCurrent => Base::Current,
                Origin::RequireUnknown => Base::Unknown,
                Origin::RequireMethod => self.method_base(invocation),
                _ => continue,
            };
            base = Some(if base == Some(Base::Unknown) {
                Base::Unknown
            } else {
                candidate
            });
        }
        base
    }

    /// The base of a `require` method: the current module's, when its receiver is the module record.
    fn method_base(&self, invocation: &Invocation<'_, '_>) -> Base {
        let receiver = invocation.receiver.or_else(|| match invocation.expression {
            Expression::StaticMemberExpression(member) => Some(&member.object),
            _ => None,
        });
        if receiver.is_some_and(|receiver| self.values(receiver).contains(&Origin::ModuleRecord)) {
            Base::Current
        } else {
            Base::Unknown
        }
    }
}

/// The function a call invokes, and its arguments, past a `.call(receiver, ...)` or
/// `.resolve(...)` wrapper.
struct Invocation<'b, 'a> {
    expression: &'b Expression<'a>,
    arguments: &'b [Argument<'a>],
    receiver: Option<&'b Expression<'a>>,
    resolve_only: bool,
}

impl<'b, 'a> Invocation<'b, 'a> {
    fn of(call: &'b CallExpression<'a>) -> Self {
        let expression = call.callee.get_inner_expression();
        let arguments = call.arguments.as_slice();
        if let Expression::StaticMemberExpression(member) = expression {
            if member.property.name == "call" {
                return Self {
                    expression: member.object.get_inner_expression(),
                    arguments: arguments.get(1..).unwrap_or_default(),
                    receiver: arguments.first().and_then(Argument::as_expression),
                    resolve_only: false,
                };
            }
            if member.property.name == "resolve" {
                return Self {
                    expression: member.object.get_inner_expression(),
                    arguments,
                    receiver: None,
                    resolve_only: true,
                };
            }
        }
        Self {
            expression,
            arguments,
            receiver: None,
            resolve_only: false,
        }
    }
}

/// The local binding an import specifier of `module` makes, with the origin it gives it.
fn import_origin<'b, 'a>(
    specifier: &'b ImportDeclarationSpecifier<'a>,
) -> Option<(&'b BindingIdentifier<'a>, Origin)> {
    match specifier {
        ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
            match specifier.imported.name().as_str() {
                "createRequire" => Some((&specifier.local, Origin::Factory)),
                "default" => Some((&specifier.local, Origin::ModuleNamespace)),
                _ => None,
            }
        }
        ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) => {
            Some((&specifier.local, Origin::ModuleNamespace))
        }
        ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) => {
            Some((&specifier.local, Origin::ModuleNamespace))
        }
    }
}

/// The origin a member of a value with `origin` has, if it has one.
fn member_origin(origin: Origin, member: &Member) -> Option<Origin> {
    match (origin, member) {
        (Origin::ModuleNamespace, Member::CreateRequire) => Some(Origin::Factory),
        (Origin::ModuleRecord, Member::Constructor) => Some(Origin::ModuleNamespace),
        (Origin::ModuleRecord, Member::Require) => Some(Origin::RequireMethod),
        _ => None,
    }
}

/// The origin of calling a value with `origin` with `input`, if calling it yields one.
fn call_origin(origin: Origin, input: &Input) -> Option<Origin> {
    match (origin, input) {
        (Origin::Factory, Input::CurrentModuleBase) => Some(Origin::RequireCurrent),
        (Origin::Factory, _) => Some(Origin::RequireUnknown),
        (
            Origin::RequireCurrent | Origin::RequireUnknown | Origin::RequireMethod,
            Input::ModuleBuiltin,
        ) => Some(Origin::ModuleNamespace),
        _ => None,
    }
}

/// The member a static property name of a loader value reads.
fn member_of(name: &str) -> Option<Member> {
    match name {
        "createRequire" => Some(Member::CreateRequire),
        "constructor" => Some(Member::Constructor),
        "require" => Some(Member::Require),
        _ => None,
    }
}

impl Flow {
    fn bindings(&self, visit: &mut impl FnMut(SymbolId)) {
        match self {
            Self::Binding(symbol, _) => visit(*symbol),
            Self::Member(value, _) | Self::Call(value, _) => value.bindings(visit),
            Self::Join(left, right) => {
                left.bindings(visit);
                right.bindings(visit);
            }
            Self::And(left, right) => {
                left.bindings(visit);
                if let Some(right) = right {
                    right.bindings(visit);
                }
            }
            Self::Root(..) => {}
        }
    }
}

mod visit;

#[cfg(test)]
mod tests;
