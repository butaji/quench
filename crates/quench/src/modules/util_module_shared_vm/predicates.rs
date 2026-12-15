//! The legacy `util.is*` predicates behind their deprecations, and `isDeepStrictEqual`.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// A legacy `util.is*` predicate: its export name, the deprecation it emits and its test.
struct Legacy {
    name: &'static str,
    code: &'static str,
    message: &'static str,
    test: LegacyTest,
}

#[derive(Clone, Copy)]
enum LegacyTest {
    Array,
    Boolean,
    Buffer,
    Null,
    NullOrUndefined,
    Number,
    String,
    Symbol,
    Undefined,
    RegExp,
    Object,
    Date,
    Error,
    Function,
    Primitive,
}

/// The module's predicate exports, in their order (lib/util.js): the deprecated legacy
/// predicates and `isDeepStrictEqual`.
enum Predicate {
    Legacy(Legacy),
    DeepStrictEqual,
}

const PREDICATES: &[Predicate] = &[
    Predicate::Legacy(Legacy {
        name: "isArray",
        code: "DEP0044",
        message: "The `util.isArray` API is deprecated. Please use `Array.isArray()` instead.",
        test: LegacyTest::Array,
    }),
    Predicate::Legacy(Legacy {
        name: "isBoolean",
        code: "DEP0045",
        message: "The `util.isBoolean` API is deprecated.  Please use `typeof arg === \"boolean\"` instead.",
        test: LegacyTest::Boolean,
    }),
    Predicate::Legacy(Legacy {
        name: "isBuffer",
        code: "DEP0046",
        message: "The `util.isBuffer` API is deprecated. Please use `Buffer.isBuffer()` instead.",
        test: LegacyTest::Buffer,
    }),
    Predicate::DeepStrictEqual,
    Predicate::Legacy(Legacy {
        name: "isNull",
        code: "DEP0050",
        message: "The `util.isNull` API is deprecated. Please use `arg === null` instead.",
        test: LegacyTest::Null,
    }),
    Predicate::Legacy(Legacy {
        name: "isNullOrUndefined",
        code: "DEP0051",
        message: "The `util.isNullOrUndefined` API is deprecated. Please use `arg === null || arg === undefined` instead.",
        test: LegacyTest::NullOrUndefined,
    }),
    Predicate::Legacy(Legacy {
        name: "isNumber",
        code: "DEP0052",
        message: "The `util.isNumber` API is deprecated. Please use `typeof arg === \"number\"` instead.",
        test: LegacyTest::Number,
    }),
    Predicate::Legacy(Legacy {
        name: "isString",
        code: "DEP0056",
        message: "The `util.isString` API is deprecated.  Please use `typeof arg === \"string\"` instead.",
        test: LegacyTest::String,
    }),
    Predicate::Legacy(Legacy {
        name: "isSymbol",
        code: "DEP0057",
        message: "The `util.isSymbol` API is deprecated.  Please use `arg === \"symbol\"` instead.",
        test: LegacyTest::Symbol,
    }),
    Predicate::Legacy(Legacy {
        name: "isUndefined",
        code: "DEP0058",
        message: "The `util.isUndefined` API is deprecated. Please use `arg === undefined` instead.",
        test: LegacyTest::Undefined,
    }),
    Predicate::Legacy(Legacy {
        name: "isRegExp",
        code: "DEP0055",
        message: "The `util.isRegExp` API is deprecated. Please use `arg instanceof RegExp` instead.",
        test: LegacyTest::RegExp,
    }),
    Predicate::Legacy(Legacy {
        name: "isObject",
        code: "DEP0053",
        message: "The `util.isObject` API is deprecated. Please use `arg !== null && typeof arg === \"object\"` instead.",
        test: LegacyTest::Object,
    }),
    Predicate::Legacy(Legacy {
        name: "isDate",
        code: "DEP0047",
        message: "The `util.isDate` API is deprecated.  Please use `arg instanceof Date` instead.",
        test: LegacyTest::Date,
    }),
    Predicate::Legacy(Legacy {
        name: "isError",
        code: "DEP0048",
        message: "The `util.isError` API is deprecated. Please use `ObjectPrototypeToString(e) === \"[object Error]\" || e instanceof Error` instead.",
        test: LegacyTest::Error,
    }),
    Predicate::Legacy(Legacy {
        name: "isFunction",
        code: "DEP0049",
        message: "The `util.isFunction` API is deprecated.  Please use `typeof arg === \"function\"` instead.",
        test: LegacyTest::Function,
    }),
    Predicate::Legacy(Legacy {
        name: "isPrimitive",
        code: "DEP0054",
        message: "The `util.isPrimitive` API is deprecated. Please use `arg === null || (typeof arg !== \"object\" && typeof arg !== \"function\")` instead.",
        test: LegacyTest::Primitive,
    }),
];

pub(super) fn export_predicates(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    for (index, predicate) in PREDICATES.iter().enumerate() {
        let Predicate::Legacy(legacy) = predicate else {
            export_functions(
                c,
                module,
                &[(
                    "isDeepStrictEqual",
                    crate::host::shared_vm::operation!("utilIsDeepStrictEqual"),
                )],
            )?;
            continue;
        };
        let data = c.number(index as f64);
        let test = function_with(
            c,
            crate::host::shared_vm::operation!("utilLegacyIs"),
            legacy.name,
            data,
        )?;
        let length = c.number(f64::from(legacy_length(legacy.test)));
        let key = c.string_rooted("length");
        install_members(
            c,
            test,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::CONFIGURABLE,
            &[length],
        )?;
        let value = deprecated_export(c, test, (legacy.code, legacy.message))?;
        let install_key = c.string_rooted(legacy.name);
        install_members(
            c,
            module,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(())
}

fn legacy_length(test: LegacyTest) -> u8 {
    match test {
        LegacyTest::RegExp | LegacyTest::Date => 0,
        LegacyTest::Array
        | LegacyTest::Boolean
        | LegacyTest::Buffer
        | LegacyTest::Null
        | LegacyTest::NullOrUndefined
        | LegacyTest::Number
        | LegacyTest::String
        | LegacyTest::Symbol
        | LegacyTest::Undefined
        | LegacyTest::Object
        | LegacyTest::Error
        | LegacyTest::Function
        | LegacyTest::Primitive => 1,
    }
}

pub(crate) fn legacy_is(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let index = c.to_number(data)? as usize;
    let value = arg(c, args, 0);
    let kind = type_of(c, value);
    let Some(Predicate::Legacy(legacy)) = PREDICATES.get(index) else {
        return Err(RootedError::host("legacy predicate index out of range"));
    };
    let matches = legacy_matches(c, value, kind, legacy.test)?;
    Ok(c.boolean(matches))
}

/// The object tests read the value's brand, its array-ness or `Buffer.isBuffer`; the rest
/// compare its kind.
fn legacy_matches(
    c: &mut Context<'_>,
    value: RootId,
    kind: ValueType,
    test: LegacyTest,
) -> Result<bool, RootedError> {
    match test {
        LegacyTest::Array => c.is_array_rooted(value),
        LegacyTest::Buffer => is_buffer(c, value),
        LegacyTest::RegExp => c.has_builtin_brand_rooted(value, BuiltinBrand::RegExp),
        LegacyTest::Date => c.has_builtin_brand_rooted(value, BuiltinBrand::Date),
        LegacyTest::Error => Ok(c.is_object_rooted(value)? && inspect::is_error(c, value)?),
        LegacyTest::Primitive => Ok(!matches!(kind, ValueType::Object | ValueType::Function)),
        LegacyTest::Boolean
        | LegacyTest::Null
        | LegacyTest::NullOrUndefined
        | LegacyTest::Number
        | LegacyTest::String
        | LegacyTest::Symbol
        | LegacyTest::Undefined
        | LegacyTest::Object
        | LegacyTest::Function => Ok(kind_test(test, kind)),
    }
}

/// `Buffer.isBuffer(value)` on the buffer module's `Buffer`.
fn is_buffer(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    let buffer = crate::host::shared_vm::commonjs::builtin!(c, "buffer")?;
    let buffer = get(c, buffer, "Buffer")?;
    let is_buffer = get(c, buffer, "isBuffer")?;
    let result = c.call_rooted(is_buffer, buffer, &[value])?;
    c.truthy_rooted(result)
}

/// The kind tests, each comparing the value's `typeof`-style kind.
fn kind_test(test: LegacyTest, kind: ValueType) -> bool {
    match test {
        LegacyTest::Boolean => kind == ValueType::Boolean,
        LegacyTest::Null => kind == ValueType::Null,
        LegacyTest::NullOrUndefined => kind.is_nullish(),
        LegacyTest::Number => kind == ValueType::Number,
        LegacyTest::String => kind == ValueType::String,
        LegacyTest::Symbol => kind == ValueType::Symbol,
        LegacyTest::Undefined => kind == ValueType::Undefined,
        LegacyTest::Object => kind == ValueType::Object,
        LegacyTest::Function => kind == ValueType::Function,
        LegacyTest::Array
        | LegacyTest::Buffer
        | LegacyTest::RegExp
        | LegacyTest::Date
        | LegacyTest::Error
        | LegacyTest::Primitive => unreachable!("object tests are dispatched by legacy_matches"),
    }
}
