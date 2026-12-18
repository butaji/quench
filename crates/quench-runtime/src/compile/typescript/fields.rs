//! Declared class fields: the language types each class field's annotation admits, kept with
//! the program's declared environment (`DeclaredTypes::fields`). A declaration is a seed, not a
//! proof (TypeScript is unsound), so a tier checks it once where a value enters and trusts it.

use crate::compile::ast_visit::{self, AstInterests, AstKind, AstVisitor, WalkControl};
use oxc_ast::ast::*;

use super::{DECLARED_ANY, TypeNames, declared_language_in, element_languages};
use crate::bytecode::DeclaredTypes;
use crate::typed_ir::language_bit;

/// Record each annotated instance and static field of every class in `program`, and each
/// annotated parameter property of a constructor (an instance field named by its parameter).
/// Run before admission, so the modifiers and signature-only members are still in place.
pub(super) fn collect<'a>(
    program: &Program<'a>,
    names: &TypeNames<'_>,
    declarations: &mut DeclaredTypes,
) {
    let mut collect = Collect {
        declarations,
        names,
    };
    ast_visit::visit_program(&mut collect, program);
}

struct Collect<'d> {
    declarations: &'d mut DeclaredTypes,
    names: &'d TypeNames<'d>,
}

impl<'a> AstVisitor<'a> for Collect<'_> {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[AstKind::Class])
    }

    fn visit_class(&mut self, class: &Class<'a>) -> WalkControl {
        // The class's span start: the explicit or implicit constructor's `Function` source span
        // starts at the same offset (`compile::class`), so the object model can key fields by it.
        let class_start = class.span.start;
        for element in &class.body.body {
            match element {
                ClassElement::PropertyDefinition(property) => self.property(class_start, property),
                ClassElement::MethodDefinition(method) if method.kind.is_constructor() => {
                    for parameter in &method.value.params.items {
                        self.parameter_property(class_start, parameter);
                    }
                }
                _ => {}
            }
        }
        if let Some(names) = layout(class) {
            self.declarations.declare_layout(class_start, names);
        }
        WalkControl::Continue
    }
}

/// The receiver layout of `class` (`DeclaredLayout`): the leading run of its instance fields
/// that define `undefined` before any code can observe the receiver, by name in order, without
/// repeats; `None` where the run is empty or the class is derived, decorated or ambient. Read
/// before admission, which erases `declare` and abstract fields (no run-time slot, skipped here)
/// and moves parameter properties into the constructor's body (stores after the fields, never
/// part of the layout); every other instance field stays a field its constructor defines first
/// thing, in class order (`compile::class::emit_instance_fields`). Static members, methods,
/// static blocks and index signatures define nothing on the receiver and are passed over. The
/// run stops at the first field it cannot prove runs no code and defines a plain string key:
/// one with an initializer (whose evaluation could reach the receiver), a computed, private,
/// string-literal or numeric key, an `accessor`, a decorated field, or `__proto__`.
fn layout(class: &Class<'_>) -> Option<Vec<Box<str>>> {
    if class.heritage.is_some() || class.declare || !class.decorators.is_empty() {
        return None;
    }
    if class.body.body.iter().any(is_decorated_member) {
        return None;
    }
    let mut names: Vec<Box<str>> = Vec::new();
    for element in &class.body.body {
        match instance_member(element) {
            FieldMember::Skip => {}
            FieldMember::Name(name) => {
                if !names.iter().any(|known| &**known == name) {
                    names.push(Box::from(name));
                }
            }
            FieldMember::End => break,
        }
    }
    (!names.is_empty()).then_some(names)
}

/// What a class member means for the instance layout.
enum FieldMember<'p> {
    /// Takes no instance slot.
    Skip,
    /// An instance field with this name.
    Name(&'p str),
    /// A member the layout cannot follow: the fields before it are all there is.
    End,
}

/// The layout role of a class member: a property's name, or the end of the fields it can follow.
fn instance_member<'p>(element: &'p ClassElement<'_>) -> FieldMember<'p> {
    match element {
        ClassElement::PropertyDefinition(property) => property_member(property),
        ClassElement::AccessorProperty(accessor) => {
            if accessor.r#static
                || accessor.r#type == AccessorPropertyType::TSAbstractAccessorProperty
            {
                FieldMember::Skip
            } else {
                FieldMember::End
            }
        }
        ClassElement::MethodDefinition(_)
        | ClassElement::StaticBlock(_)
        | ClassElement::TSIndexSignature(_) => FieldMember::Skip,
    }
}

/// The layout role of a property definition.
fn property_member<'p>(property: &'p PropertyDefinition<'_>) -> FieldMember<'p> {
    if property.r#static
        || property.declare
        || property.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition
    {
        return FieldMember::Skip;
    }
    let PropertyKey::StaticIdentifier(identifier) = &property.key else {
        return FieldMember::End;
    };
    if property.computed || property.value.is_some() || identifier.name.as_str() == "__proto__" {
        return FieldMember::End;
    }
    FieldMember::Name(identifier.name.as_str())
}

/// Whether a class member carries a decorator, itself or on one of a method's parameters.
fn is_decorated_member(element: &ClassElement<'_>) -> bool {
    match element {
        ClassElement::PropertyDefinition(property) => !property.decorators.is_empty(),
        ClassElement::AccessorProperty(accessor) => !accessor.decorators.is_empty(),
        ClassElement::MethodDefinition(method) => {
            !method.decorators.is_empty()
                || method
                    .value
                    .params
                    .items
                    .iter()
                    .any(|parameter| !parameter.decorators.is_empty())
        }
        _ => false,
    }
}

impl Collect<'_> {
    /// A class property with a non-computed identifier key and a type annotation. Private
    /// `#names`, computed keys, `declare` and abstract fields are not recorded: the first two
    /// have no name the object model reads, the last two have no run-time slot of their own.
    /// An optional field admits `undefined`.
    fn property(&mut self, class_start: u32, property: &PropertyDefinition<'_>) {
        if property.computed
            || property.declare
            || property.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition
        {
            return;
        }
        let PropertyKey::StaticIdentifier(identifier) = &property.key else {
            return;
        };
        let Some(annotation) = &property.type_annotation else {
            return;
        };
        let mut languages = declared_language_in(&annotation.type_annotation, self.names);
        let elements = element_languages(&annotation.type_annotation, self.names);
        if property.optional {
            languages |= language_bit(crate::ValueType::Undefined);
        }
        if languages != DECLARED_ANY || elements != DECLARED_ANY {
            self.declarations.declare_field(
                class_start,
                identifier.name.as_str(),
                languages,
                elements,
                property.r#static,
            );
        }
    }

    /// A constructor parameter with an accessibility, `readonly` or `override` modifier: a
    /// parameter property, which declares an instance field of its name.
    fn parameter_property(&mut self, class_start: u32, parameter: &FormalParameter<'_>) {
        if parameter.accessibility.is_none() && !parameter.readonly && !parameter.r#override {
            return;
        }
        let (Some(name), Some(annotation)) = (
            parameter.pattern.get_identifier_name(),
            &parameter.type_annotation,
        ) else {
            return;
        };
        let languages = declared_language_in(&annotation.type_annotation, self.names);
        let elements = element_languages(&annotation.type_annotation, self.names);
        if languages != DECLARED_ANY || elements != DECLARED_ANY {
            self.declarations
                .declare_field(class_start, name.as_ref(), languages, elements, false);
        }
    }
}

#[cfg(test)]
#[path = "fields/tests.rs"]
mod tests;
