mod initializer_names;
mod instance_fields;
mod keys;
mod lower;
mod method_name;
mod methods;
mod source_span;
use keys::*;
pub(super) use method_name::class_method_function_name;
pub(super) use source_span::class_method_source_span;

use super::*;
use crate::bytecode::{CALL_INVOKE, REGISTER_MOVE, Traits, the_op};
use initializer_names::function_parameter_names;

/// The arguments of `Object.setPrototypeOf` as the class lowering calls it: target and prototype.
const SET_PROTOTYPE_ARGUMENTS: u16 = 2;
/// The op that puts a block-scoped binding into its TDZ.
const TDZ_INIT: Op = the_op(Traits::TDZ_INITIALIZE);
/// The op that checks a class `extends` value.
const CLASS_HERITAGE_CHECK: Op = the_op(Traits::CLASS_HERITAGE_CHECK);
/// The op that makes a closure of a function id.
const CLOSURE_MAKER: Op = the_op(Traits::MAKES_CLOSURE);
use super::rewrite::JUMP;

/// Which half of an accessor a definition makes: a getter or a setter.
#[derive(Clone, Copy)]
pub(in crate::compile) enum AccessorKind {
    Get,
    Set,
}

impl AccessorKind {
    /// The word that names the half in a function name (`get x`) and in a source keyword.
    pub(in crate::compile) fn name(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Set => "set",
        }
    }

    /// The function-name prefix a computed-key name stamps on the half's function.
    pub(in crate::compile) fn name_prefix(self) -> u32 {
        match self {
            Self::Get => crate::bytecode::FUNCTION_NAME_PREFIX_GETTER,
            Self::Set => crate::bytecode::FUNCTION_NAME_PREFIX_SETTER,
        }
    }

    /// The property-definition mode of the half: a class's accessors are non-enumerable, an
    /// object literal's are enumerable.
    pub(in crate::compile) fn mode(
        self,
        enumerable: bool,
    ) -> crate::bytecode::PropertyDefinitionMode {
        use crate::bytecode::PropertyDefinitionMode as Mode;
        match (self, enumerable) {
            (Self::Get, false) => Mode::Getter,
            (Self::Set, false) => Mode::Setter,
            (Self::Get, true) => Mode::EnumerableGetter,
            (Self::Set, true) => Mode::EnumerableSetter,
        }
    }
}
/// The op that converts a computed key to a property key.
const PROPERTY_KEY_CONVERT: Op = the_op(Traits::PROPERTY_KEY_CONVERT);
/// The op that sets a function name from a computed key.
const FUNCTION_NAME_KEY_SET: Op = the_op(Traits::FUNCTION_NAME_KEY_SET);
/// The op that defines a computed-key field on an instance.
const COMPUTED_FIELD_DEFINE: Op = the_op(Traits::COMPUTED_FIELD_DEFINE);
/// The op that defines a property from a definition record.
const PROPERTY_RECORD_DEFINE: Op = the_op(Traits::PROPERTY_RECORD_DEFINE);
/// The op that loads `this`.
const THIS_LOAD: Op = the_op(Traits::THIS_LEAF);

/// The rejection for a class field key the compiler does not lower.
const CLASS_FIELD_KEY_UNSUPPORTED: &str = "class field key is unsupported";

impl FunctionCompiler<'_, '_> {
    pub(super) fn class_expression(&mut self, class: &Class<'_>) -> Register {
        self.lower_class(class, false, None)
    }

    pub(super) fn named_class_expression(&mut self, class: &Class<'_>, name: &str) -> Register {
        self.lower_class(class, false, Some(name))
    }

    pub(super) fn class_declaration(&mut self, class: &Class<'_>) {
        self.lower_class(class, true, None);
    }

    /// The private names of the class's instance methods and accessors, each installed once,
    /// in element order.
    fn instance_private_methods(&mut self, class: &Class<'_>) -> Vec<Atom> {
        let instance_private_method_spans: Vec<_> = class
            .body
            .body
            .iter()
            .flat_map(|element| {
                let (name, backing) = match element {
                    ClassElement::MethodDefinition(method) if !method.r#static => (
                        matches!(&method.key, PropertyKey::PrivateIdentifier(_))
                            .then(|| method.key.span()),
                        None,
                    ),
                    ClassElement::AccessorProperty(accessor) if !accessor.r#static => (
                        matches!(&accessor.key, PropertyKey::PrivateIdentifier(_))
                            .then(|| accessor.key.span()),
                        Some(accessor.span),
                    ),
                    _ => (None, None),
                };
                name.into_iter().chain(backing)
            })
            .collect();
        let mut installed_private_names = FxHashSet::default();
        instance_private_method_spans
            .iter()
            .map(|span| self.owner.private_name_atom(*span))
            .filter(|atom| installed_private_names.insert(*atom))
            .collect()
    }

    fn define_class_method(
        &mut self,
        target: Register,
        function: Register,
        computed_key: Option<Register>,
        name: Option<&str>,
    ) {
        if let Some(key) = computed_key {
            self.emit(
                FUNCTION_NAME_KEY_SET,
                function,
                key,
                Register::from_raw(0),
                crate::bytecode::FUNCTION_NAME_PREFIX_NONE,
            );
        }
        let key =
            computed_key.unwrap_or_else(|| self.literal(Constant::String(name.unwrap().into())));
        let mode = if name.is_some_and(|name| name.starts_with("\0quench:private:")) {
            crate::bytecode::PropertyDefinitionMode::ReadonlyMethod
        } else {
            crate::bytecode::PropertyDefinitionMode::Method
        };
        self.emit(PROPERTY_RECORD_DEFINE, function, target, key, mode.word());
    }

    fn define_class_accessor(
        &mut self,
        target: Register,
        function: Register,
        computed_key: Option<Register>,
        name: Option<&str>,
        accessor: AccessorKind,
    ) {
        let key = computed_key.unwrap_or_else(|| {
            self.literal(Constant::String(name.expect("named class accessor").into()))
        });
        let mode = accessor.mode(false);
        self.emit(PROPERTY_RECORD_DEFINE, function, target, key, mode.word());
    }

    fn set_prototype(&mut self, target: Register, prototype: Register) {
        // The intrinsic `Object.setPrototypeOf`, whatever `Object` names here.
        let setter = self.load_name(crate::bytecode::INTRINSIC_SET_PROTOTYPE_OF_BINDING);
        let base = self.regs.next_reg;
        let target_arg = self.reg();
        self.emit(REGISTER_MOVE, target_arg, target, Register::from_raw(0), 0);
        let prototype_arg = self.reg();
        self.emit(
            REGISTER_MOVE,
            prototype_arg,
            prototype,
            Register::from_raw(0),
            0,
        );
        let result = self.reg();
        self.emit(
            CALL_INVOKE,
            result,
            setter,
            setter,
            crate::bytecode::ImmediateLayout::call_immediate(
                base,
                SET_PROTOTYPE_ARGUMENTS,
                false,
                false,
            ),
        );
    }

    fn set_class_field_function_name(&mut self, field: ClassField<'_>, value: Register) {
        if !class_field_value(field).is_some_and(Self::anonymous_function_definition) {
            return;
        }
        let key = class_field_key(field);
        let computed_key = if class_field_computed(field) {
            Some(self.load_name(&computed_field_key_name(class_field_span(field).start)))
        } else {
            self.unit_key(key)
        };
        if let Some(key) = computed_key {
            self.emit(
                FUNCTION_NAME_KEY_SET,
                value,
                key,
                Register::from_raw(0),
                crate::bytecode::FUNCTION_NAME_PREFIX_NONE,
            );
        } else {
            let name = match key {
                PropertyKey::PrivateIdentifier(identifier) => Some(format!("#{}", identifier.name)),
                _ => class_method_name(key),
            };
            if let Some(name) = name {
                let atom = self.owner.atom(&name);
                self.emit_function_name(value, atom);
            }
        }
    }

    fn unit_key(&mut self, key: &PropertyKey<'_>) -> Option<Register> {
        let PropertyKey::StringLiteral(value) = key else {
            return None;
        };
        match super::string::constant(value) {
            Constant::StringUnits(units) => Some(self.literal(Constant::StringUnits(units))),
            _ => None,
        }
    }
}

/// The statements of a method's body, none when it has no body.
fn method_statements<'m>(method: &'m MethodDefinition<'_>) -> &'m [Statement<'m>] {
    method
        .value
        .body
        .as_ref()
        .map_or(&[][..], |body| body.statements.as_slice())
}

fn class_field_key<'a>(field: ClassField<'a>) -> &'a PropertyKey<'a> {
    match field {
        ClassField::Property(field) => &field.key,
        ClassField::AutoAccessor { accessor, .. } => &accessor.key,
    }
}

fn class_field_static(field: ClassField<'_>) -> bool {
    match field {
        ClassField::Property(field) => field.r#static,
        ClassField::AutoAccessor { accessor, .. } => accessor.r#static,
    }
}

fn class_field_computed(field: ClassField<'_>) -> bool {
    match field {
        ClassField::Property(field) => field.computed,
        ClassField::AutoAccessor { accessor, .. } => accessor.computed,
    }
}

fn class_field_span(field: ClassField<'_>) -> Span {
    match field {
        ClassField::Property(field) => field.span,
        ClassField::AutoAccessor { accessor, .. } => accessor.span,
    }
}

fn class_field_initializer_name(start: u32) -> String {
    format!("\0quench:field-initializer:{start}")
}

/// The identifiers a function initializer references, and whether it reads `new.target` or
/// calls `eval` directly, either of which ties it to its own activation.
#[derive(Default)]
struct InitializerReferences<'a> {
    names: Vec<&'a str>,
    activation_bound: bool,
}

impl<'a> super::ast_visit::AstVisitor<'a> for InitializerReferences<'a> {
    fn interests(&self) -> super::ast_visit::AstInterests {
        super::ast_visit::AstInterests::visit(&[
            super::ast_visit::AstKind::IdentifierReference,
            super::ast_visit::AstKind::NewTarget,
            super::ast_visit::AstKind::CallExpression,
        ])
    }

    fn visit_identifier_reference(
        &mut self,
        identifier: &oxc_ast::ast::IdentifierReference<'a>,
    ) -> super::ast_visit::WalkControl {
        self.names.push(identifier.name.as_str());
        super::ast_visit::WalkControl::Continue
    }

    fn visit_new_target(&mut self, _: &oxc_ast::ast::NewTarget) -> super::ast_visit::WalkControl {
        self.activation_bound = true;
        super::ast_visit::WalkControl::Continue
    }

    fn visit_call_expression(
        &mut self,
        call: &oxc_ast::ast::CallExpression<'a>,
    ) -> super::ast_visit::WalkControl {
        if super::early::is_direct_eval_call(call) {
            self.activation_bound = true;
        }
        super::ast_visit::WalkControl::Continue
    }
}

impl FunctionCompiler<'_, '_> {
    /// Whether a field initializer evaluates the same in the constructor as in its
    /// initializer function. Both run with the same receiver and home object inside the same
    /// enclosing scopes, so its names resolve the same unless the constructor itself binds
    /// one, and the constructor runs no code of its own before its fields. `new.target` and
    /// direct `eval` see the activation; an initializer can name neither `arguments` nor
    /// `await` or `yield` (early errors).
    fn initializer_inlines(&mut self, initializer: &Expression<'_>) -> bool {
        let mut references = InitializerReferences::default();
        super::ast_visit::visit_expression(&mut references, initializer);
        // A name a function initializer binds as a parameter resolves inside it, to that
        // parameter or an inner shadow, never to the constructor's binding.
        let own = function_parameter_names(initializer);
        !references.activation_bound
            && references
                .names
                .iter()
                .filter(|name| !own.contains(name))
                .all(|name| {
                    let atom = self.owner.atom(name);
                    !self.binds_own_name(atom)
                })
    }
}

/// Whether a field initializer reads nothing its scope or receiver could change: a static
/// constant (`binding_time::expression`), or an array or object literal of static constants
/// with plain keys. Each evaluation still makes a fresh array or object.
fn observes_nothing(initializer: &Expression<'_>) -> bool {
    let constant = |value: &Expression<'_>| binding_time::expression(value).is_some();
    match initializer {
        Expression::ParenthesizedExpression(inner) => observes_nothing(&inner.expression),
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .all(|element| element.as_expression().is_some_and(constant)),
        Expression::ObjectExpression(object) => object.properties.iter().all(|property| {
            matches!(
                property,
                ObjectPropertyKind::ObjectProperty(property)
                    if property.kind == PropertyKind::Init
                        && !property.computed
                        && !property.method
                        && !property.shorthand
                        && constant(&property.value)
            )
        }),
        value => constant(value),
    }
}

pub(super) fn class_field_value<'a>(field: ClassField<'a>) -> Option<&'a Expression<'a>> {
    match field {
        ClassField::Property(field) => field.value.as_ref(),
        ClassField::AutoAccessor { accessor, .. } => accessor.value.as_ref(),
    }
}

/// The value of a field whose initializer is a constant. Evaluating one observes nothing an
/// initializer function would provide (its receiver, home object or new.target) and names
/// no function, so the definition stores the constant itself.
fn class_field_constant(field: ClassField<'_>) -> Option<Constant> {
    class_field_value(field).and_then(super::binding_time::expression)
}

/// The initializer expression a field evaluates in a function of its own: any but a constant.
fn class_field_initializer<'a>(field: ClassField<'a>) -> Option<&'a Expression<'a>> {
    class_field_value(field).filter(|_| class_field_constant(field).is_none())
}
