//! The language types a TypeScript type admits at run time (`declared_language_in`,
//! `element_languages`), each a set of `typed_ir` language bits, and the type-level names they
//! resolve against.

use super::*;

/// No declared fact: every language type (`typed_ir::ANY_LANGUAGES`, the bits of `Type::ANY`).
pub(crate) const DECLARED_ANY: u16 = crate::typed_ir::ANY_LANGUAGES;

/// The language types a TypeScript type admits at run time, `DECLARED_ANY` where it does not
/// name a closed set. A program's own type names are not known here (`declared_language_in`).
pub(super) fn declared_language(ty: &TSType<'_>) -> u16 {
    declared_language_in(ty, &TypeNames::default())
}

/// The language types a TypeScript type admits at run time, with the program's type-level names
/// (`TypeNames`) resolved.
pub(in crate::compile) fn declared_language_in(ty: &TSType<'_>, names: &TypeNames<'_>) -> u16 {
    languages(ty, names, 0)
}

/// How many alias expansions a name may take before it is open (a cycle is cut here).
const MAX_ALIAS_DEPTH: u8 = 8;

pub(super) fn languages(ty: &TSType<'_>, names: &TypeNames<'_>, depth: u8) -> u16 {
    if let Some(set) = keyword_languages(ty).or_else(|| structural_languages(ty)) {
        return set;
    }
    match ty {
        TSType::TSTypeOperatorType(operator)
            if matches!(operator.operator, TSTypeOperatorOperator::Readonly) =>
        {
            languages(&operator.type_annotation, names, depth)
        }
        TSType::TSParenthesizedType(inner) => languages(&inner.type_annotation, names, depth),
        TSType::TSUnionType(union) => union
            .types
            .iter()
            .fold(0, |set, member| set | languages(member, names, depth)),
        TSType::TSIntersectionType(intersection) => {
            intersection_languages(&intersection.types, names, depth)
        }
        // A conditional type is one of its branches. Its `infer` names are type-level bindings, which
        // `TypeNames` already makes unknown wherever they appear, so a branch naming one stays open.
        TSType::TSConditionalType(conditional) => {
            languages(&conditional.true_type, names, depth)
                | languages(&conditional.false_type, names, depth)
        }
        TSType::TSTypeReference(reference) => reference_languages(reference, names, depth),
        // `this`, `typeof x`, `T[K]`, `import()`, qualified names and the rest are DECLARED_ANY.
        _ => DECLARED_ANY,
    }
}

/// The language types of the keyword types, and of the array and tuple types.
fn keyword_languages(ty: &TSType<'_>) -> Option<u16> {
    use crate::ValueType as V;
    Some(match ty {
        TSType::TSNumberKeyword(_) => language_bit(V::Number),
        TSType::TSStringKeyword(_) | TSType::TSTemplateLiteralType(_) => language_bit(V::String),
        TSType::TSBooleanKeyword(_) => language_bit(V::Boolean),
        TSType::TSBigIntKeyword(_) => language_bit(V::BigInt),
        TSType::TSSymbolKeyword(_) => language_bit(V::Symbol),
        TSType::TSUndefinedKeyword(_) | TSType::TSVoidKeyword(_) => language_bit(V::Undefined),
        TSType::TSNullKeyword(_) => language_bit(V::Null),
        TSType::TSObjectKeyword(_) => language_bit(V::Object) | language_bit(V::Function),
        TSType::TSArrayType(_) | TSType::TSTupleType(_) => bits::ARRAY,
        _ => return None,
    })
}

/// The language types of the structural types: a literal of properties and methods, a function
/// type, a literal type, the `keyof` and `unique` operators, a mapped type that is an object, and
/// the `Array` and `ReadonlyArray` names.
fn structural_languages(ty: &TSType<'_>) -> Option<u16> {
    use crate::ValueType as V;
    Some(match ty {
        // A literal of properties and methods is a plain object's type. A call or construct signature
        // admits functions, and an empty literal admits every primitive: neither names the plain set.
        TSType::TSTypeLiteral(literal) if is_plain_members(&literal.members) => bits::OBJECT_PLAIN,
        TSType::TSFunctionType(_) | TSType::TSConstructorType(_) => language_bit(V::Function),
        TSType::TSLiteralType(literal) => literal_languages(&literal.literal),
        // `keyof X` is a property key: a string, a number or a symbol. `unique symbol` is a symbol.
        TSType::TSTypeOperatorType(operator)
            if matches!(operator.operator, TSTypeOperatorOperator::Keyof) =>
        {
            language_bit(V::String) | language_bit(V::Number) | language_bit(V::Symbol)
        }
        TSType::TSTypeOperatorType(operator)
            if matches!(operator.operator, TSTypeOperatorOperator::Unique) =>
        {
            language_bit(V::Symbol)
        }
        // A mapped type is an object, unless it maps over `keyof T`: a homomorphic mapped type over a
        // primitive `T` is that primitive, and a key remapping (`as`) can produce `{}`.
        TSType::TSMappedType(mapped)
            if mapped.name_type.is_none() && !is_keyof(&mapped.constraint) =>
        {
            language_bit(V::Object)
        }
        TSType::TSTypeReference(reference) if is_array_reference(reference) => bits::ARRAY,
        _ => return None,
    })
}

/// Whether a type literal's members are properties and methods only, with at least one.
fn is_plain_members(members: &[TSSignature<'_>]) -> bool {
    !members.is_empty()
        && members.iter().all(|member| {
            !matches!(
                member,
                TSSignature::TSCallSignatureDeclaration(_)
                    | TSSignature::TSConstructSignatureDeclaration(_)
            )
        })
}

/// The language types of a literal type.
fn literal_languages(literal: &TSLiteral<'_>) -> u16 {
    use crate::ValueType as V;
    match literal {
        TSLiteral::NumericLiteral(_) => language_bit(V::Number),
        TSLiteral::StringLiteral(_) | TSLiteral::TemplateLiteral(_) => language_bit(V::String),
        TSLiteral::BooleanLiteral(_) => language_bit(V::Boolean),
        TSLiteral::BigIntLiteral(_) => language_bit(V::BigInt),
        TSLiteral::UnaryExpression(_) => language_bit(V::Number) | language_bit(V::BigInt),
    }
}

/// Whether a type reference names the builtin `Array` or `ReadonlyArray`.
fn is_array_reference(reference: &TSTypeReference<'_>) -> bool {
    matches!(&reference.type_name, TSTypeName::IdentifierReference(name) if matches!(name.name.as_str(), "Array" | "ReadonlyArray"))
}

/// The object-family bits: `OBJECT`, `FUNCTION`, and the exact plain object and array bits.
const OBJECT_FAMILY: u16 = bits::OBJECT | bits::FUNCTION | bits::ARRAY | bits::OBJECT_PLAIN;

/// Whether `ty` is `keyof X`.
fn is_keyof(ty: &TSType<'_>) -> bool {
    matches!(ty, TSType::TSTypeOperatorType(operator) if operator.operator == TSTypeOperatorOperator::Keyof)
}

/// The language types of an intersection: the members' common values. Every member must be known
/// (an open member is `DECLARED_ANY`). An empty common set is not trusted (a brand such as
/// `string & { __brand: 1 }` has no value this pass can name), so it is `DECLARED_ANY` too.
///
/// A plain object or an array is an object (`OBJECT` is set with it, as a tag sets both), so the
/// members compare on the `OBJECT` family bit. An intersection of object types is `OBJECT`, and
/// keeps `OBJECT_PLAIN` only when every member is plain-object-shaped.
fn intersection_languages(members: &[TSType<'_>], names: &TypeNames<'_>, depth: u8) -> u16 {
    let mut common = DECLARED_ANY;
    let mut all_plain = true;
    for member in members {
        let set = languages(member, names, depth);
        if set == DECLARED_ANY {
            return DECLARED_ANY;
        }
        all_plain &= (set & !bits::OBJECT_PLAIN) == 0;
        let object = if set & (bits::OBJECT_PLAIN | bits::ARRAY) != 0 {
            bits::OBJECT
        } else {
            0
        };
        common &= set | object;
    }
    if common == 0 {
        DECLARED_ANY
    } else if common & (bits::OBJECT | bits::FUNCTION) == 0 || all_plain {
        common
    } else {
        (common & !OBJECT_FAMILY) | bits::OBJECT | (common & bits::FUNCTION)
    }
}

/// The language types a named type denotes: what the program declares it to be (an alias's
/// expansion, an interface's object or function, a class's object, an enum's values), else the
/// builtin global of that name.
fn reference_languages(reference: &TSTypeReference<'_>, names: &TypeNames<'_>, depth: u8) -> u16 {
    use crate::ValueType as V;
    let TSTypeName::IdentifierReference(identifier) = &reference.type_name else {
        return DECLARED_ANY;
    };
    match names.get(identifier.name.as_str()) {
        Some(Named::Alias { annotation, open }) => {
            alias_languages(annotation, open, reference, names, depth)
        }
        Some(Named::Interface) => language_bit(V::Object) | language_bit(V::Function),
        Some(Named::Class(_)) => language_bit(V::Object),
        Some(Named::Enum(bits)) => bits,
        Some(Named::Resolved {
            languages, alias, ..
        }) => {
            if alias && reference.type_arguments.is_some() {
                DECLARED_ANY
            } else {
                languages
            }
        }
        Some(Named::Unknown) => DECLARED_ANY,
        None => builtin_languages(
            identifier.name.as_str(),
            reference.type_arguments.as_deref(),
            names,
            depth,
        ),
    }
}

/// The language types of a type alias the program declares: its expansion, unless the alias is
/// open, or is applied to type arguments, or nests too deep.
fn alias_languages(
    annotation: &TSType<'_>,
    open: bool,
    reference: &TSTypeReference<'_>,
    names: &TypeNames<'_>,
    depth: u8,
) -> u16 {
    if open || reference.type_arguments.is_some() || depth >= MAX_ALIAS_DEPTH {
        DECLARED_ANY
    } else {
        languages(annotation, names, depth + 1)
    }
}

/// The language types of a builtin global type the program does not declare, with its type
/// arguments: the library generics whose result is known from their arguments, else the builtin
/// object globals (`builtin_object`).
///
/// `Partial`, `Required` and `Readonly` map their argument: a homomorphic mapped type is the
/// argument's primitive where it is one, and an object otherwise. `Pick` keeps the argument's
/// primitive too, and the object it names; `Pick` over non-literal keys and `Omit` (which can be
/// `{}`, admitting every primitive) stay open. `NonNullable` removes `null` and `undefined`, and
/// is open where nothing is left to name. `Record` over `string` keys is an object, unless its
/// values are `any` or `unknown` (then a function admits it too).
fn builtin_languages(
    name: &str,
    arguments: Option<&TSTypeParameterInstantiation<'_>>,
    names: &TypeNames<'_>,
    depth: u8,
) -> u16 {
    use crate::ValueType as V;
    let params: &[TSType<'_>] = arguments.map_or(&[], |arguments| arguments.params.as_slice());
    match (name, params) {
        ("Partial" | "Required" | "Readonly", [target]) => {
            languages(target, names, depth) | language_bit(V::Object)
        }
        ("NonNullable", [target]) => match languages(target, names, depth)
            & !(language_bit(V::Null) | language_bit(V::Undefined))
        {
            0 => DECLARED_ANY,
            set => set,
        },
        ("Pick", [target, keys]) if string_literal_keys(keys) => {
            languages(target, names, depth) | language_bit(V::Object)
        }
        ("Record", [key, value])
            if (matches!(key, TSType::TSStringKeyword(_)) || string_literal_keys(key))
                && !matches!(value, TSType::TSAnyKeyword(_) | TSType::TSUnknownKeyword(_)) =>
        {
            language_bit(V::Object)
        }
        _ => builtin_object(name),
    }
}

/// Whether `ty` names one or more string keys: a string literal, or a union of them.
fn string_literal_keys(ty: &TSType<'_>) -> bool {
    match ty {
        TSType::TSLiteralType(literal) => matches!(literal.literal, TSLiteral::StringLiteral(_)),
        TSType::TSUnionType(union) => {
            !union.types.is_empty() && union.types.iter().all(string_literal_keys)
        }
        TSType::TSParenthesizedType(inner) => string_literal_keys(&inner.type_annotation),
        _ => false,
    }
}

/// The language types of a builtin object global the program does not declare: the object
/// globals, `Function` for callables. `String`, `Number` and `Boolean` admit primitives and
/// boxes alike, and `Object` admits anything, so they stay `DECLARED_ANY`.
fn builtin_object(name: &str) -> u16 {
    use crate::ValueType as V;
    match name {
        "Function" => language_bit(V::Function),
        "Array" | "ReadonlyArray" => bits::ARRAY,
        "Map" | "Set" | "WeakMap" | "WeakSet" | "Date" | "RegExp" | "Promise" | "Error"
        | "Uint8Array" | "Uint8ClampedArray" | "Uint16Array" | "Int16Array" | "Uint32Array"
        | "Int32Array" | "Float32Array" | "Float64Array" | "ArrayBuffer" | "DataView" => {
            language_bit(V::Object)
        }
        _ => DECLARED_ANY,
    }
}

/// The language types of the elements an array type holds: `T[]`, `readonly T[]`, `Array<T>` and
/// `ReadonlyArray<T>` hold `T`s, and a tuple holds the union of its elements (a rest element's
/// elements included, an optional element may be `undefined`). Any other type, an empty tuple, or
/// an array of an open type, is `DECLARED_ANY`.
pub(in crate::compile) fn element_languages(ty: &TSType<'_>, names: &TypeNames<'_>) -> u16 {
    match ty {
        TSType::TSArrayType(array) => declared_language_in(&array.element_type, names),
        TSType::TSParenthesizedType(inner) => element_languages(&inner.type_annotation, names),
        TSType::TSTypeOperatorType(operator)
            if operator.operator == TSTypeOperatorOperator::Readonly =>
        {
            element_languages(&operator.type_annotation, names)
        }
        TSType::TSTupleType(tuple) if !tuple.element_types.is_empty() => {
            tuple.element_types.iter().fold(0, |set, element| {
                set | tuple_element_languages(element, names)
            })
        }
        // A labelled rest element, `...tail: T[]`, is the rest of a named member.
        TSType::TSNamedTupleMember(member) => member
            .element_type
            .as_ts_type()
            .map_or(DECLARED_ANY, |element| element_languages(element, names)),
        TSType::TSTypeReference(reference) => {
            match (&reference.type_name, reference.type_arguments.as_deref()) {
                (TSTypeName::IdentifierReference(name), Some(arguments))
                    if matches!(name.name.as_str(), "Array" | "ReadonlyArray")
                        && arguments.params.len() == 1 =>
                {
                    declared_language_in(&arguments.params[0], names)
                }
                _ => DECLARED_ANY,
            }
        }
        _ => DECLARED_ANY,
    }
}

/// The language types of one tuple element: `T`, `T?` (with `undefined`), `...T` (the elements of
/// the array `T`), and a labelled `label: T` or `label?: T` (or `...label: T[]`).
pub(super) fn tuple_element_languages(element: &TSTupleElement<'_>, names: &TypeNames<'_>) -> u16 {
    use crate::ValueType as V;
    match element {
        TSTupleElement::TSOptionalType(optional) => {
            declared_language_in(&optional.type_annotation, names) | language_bit(V::Undefined)
        }
        TSTupleElement::TSRestType(rest) => element_languages(&rest.type_annotation, names),
        _ => match element.as_ts_type() {
            Some(TSType::TSNamedTupleMember(member)) => {
                let set = tuple_element_languages(&member.element_type, names);
                if member.optional {
                    set | language_bit(V::Undefined)
                } else {
                    set
                }
            }
            Some(ty) => declared_language_in(ty, names),
            None => DECLARED_ANY,
        },
    }
}
