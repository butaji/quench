//! Node's coded error prototypes and shared private brand.

pub(crate) mod codes;

use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    install_members, Accessor, AccessorName, Attrs, Key, Member, Method, MethodData,
};
use crate::modules::event_target_shared_vm::{Attr, DataValue};
use crate::modules::js::{get, node_state};
use codes::Code;
use quench_runtime::{NativeContext, RootId, RootedError};

pub(crate) struct NodeErrorApi {
    brand: RootId,
    prototypes: std::collections::HashMap<PrototypeKey, RootId>,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ErrorClass {
    Error,
    TypeError,
    RangeError,
}
impl ErrorClass {
    fn create(self, context: &mut NativeContext<'_>, message: &str) -> Result<RootId, RootedError> {
        match self {
            Self::Error => context.error_rooted(message),
            Self::TypeError => context.type_error_rooted(message),
            Self::RangeError => context.range_error_rooted(message),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ErrorPresentation {
    Direct,
    HiddenStackFrames,
}
type PrototypeKey = (Code, ErrorClass, ErrorPresentation);

/// The prototype already made for `key`, if any.
fn known_prototype(context: &mut NativeContext<'_>, key: PrototypeKey) -> Option<RootId> {
    let state = node_state(context);
    let state = state.borrow();
    state
        .apis
        .node_error_api
        .as_ref()
        .and_then(|api| api.prototypes.get(&key))
        .copied()
}

/// Retains `prototype` as the one made for `key`.
fn record_prototype(
    context: &mut NativeContext<'_>,
    key: PrototypeKey,
    prototype: RootId,
) -> Result<RootId, RootedError> {
    let prototype = context.retain(prototype)?;
    let state = node_state(context);
    state
        .borrow_mut()
        .apis
        .node_error_api
        .as_mut()
        .expect("initialized error API")
        .prototypes
        .insert(key, prototype);
    Ok(prototype)
}

/// Node's private brand (`kIsNodeError`), made with the error API on first use.
fn node_error_brand(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let state = node_state(context);
    if let Some(api) = state.borrow().apis.node_error_api.as_ref() {
        return Ok(api.brand);
    }
    let brand = context.symbol_rooted(Some("kIsNodeError"));
    let brand = context.retain(brand)?;
    state.borrow_mut().apis.node_error_api = Some(NodeErrorApi {
        brand,
        prototypes: std::collections::HashMap::new(),
    });
    Ok(brand)
}

/// The `constructor` getter that reports `constructor`.
fn constructor_getter(
    context: &mut NativeContext<'_>,
    prototype: RootId,
    constructor: RootId,
) -> Result<(), RootedError> {
    let members = [Member::Accessor(Accessor {
        key: Key::Name("constructor"),
        getter: marked_operation!("nodeErrorConstructor"),
        setter: None,
        getter_data: MethodData::Capture(0),
        setter_data: MethodData::Plain,
        naming: AccessorName::Keyed,
    })];
    install_members(
        context,
        prototype,
        &members,
        Attrs::CONFIGURABLE,
        &[constructor],
    )
}

fn coded_error_prototype(
    context: &mut NativeContext<'_>,
    code: Code,
    class: ErrorClass,
) -> Result<RootId, RootedError> {
    let key = (code, class, ErrorPresentation::Direct);
    if let Some(prototype) = known_prototype(context, key) {
        return Ok(prototype);
    }
    let brand_key = node_error_brand(context)?;
    let base_error = class.create(context, "")?;
    let base_prototype = context.prototype_rooted(base_error)?;
    let base = get(context, base_prototype, "constructor")?;
    let prototype = context.object_rooted()?;
    context.set_prototype_rooted(prototype, base_prototype)?;
    constructor_getter(context, prototype, base)?;
    let brand = [Member::Accessor(Accessor {
        key: Key::Rooted(brand_key),
        getter: marked_operation!("nodeErrorBrand"),
        setter: None,
        getter_data: MethodData::Plain,
        setter_data: MethodData::Plain,
        naming: AccessorName::Exact("get [kIsNodeError]"),
    })];
    install_members(context, prototype, &brand, Attrs::CONFIGURABLE, &[])?;
    let code_root = context.string_rooted(code.as_str());
    let to_string = [Member::Method(Method::named(
        "toString",
        marked_operation!("nodeErrorToString"),
        MethodData::Capture(0),
    ))];
    install_members(context, prototype, &to_string, Attrs::HIDDEN, &[code_root])?;
    record_prototype(context, key, prototype)
}

/// Validators use a distinct subclass while inheriting the code and brand.
pub(super) fn hide_type_error(
    context: &mut NativeContext<'_>,
    error: RootId,
    code: Code,
) -> Result<(), RootedError> {
    hide_error(context, error, code, ErrorClass::TypeError)
}

pub(super) fn hide_range_error(
    context: &mut NativeContext<'_>,
    error: RootId,
    code: Code,
) -> Result<(), RootedError> {
    hide_error(context, error, code, ErrorClass::RangeError)
}

fn hide_error(
    context: &mut NativeContext<'_>,
    error: RootId,
    code: Code,
    class: ErrorClass,
) -> Result<(), RootedError> {
    let base = coded_error_prototype(context, code, class)?;
    let key = (code, class, ErrorPresentation::HiddenStackFrames);
    let prototype = match known_prototype(context, key) {
        Some(prototype) => prototype,
        None => {
            let constructor = get(context, base, "constructor")?;
            let prototype = context.object_rooted()?;
            constructor_getter(context, prototype, constructor)?;
            context.set_prototype_rooted(prototype, base)?;
            record_prototype(context, key, prototype)?
        }
    };
    context.set_prototype_rooted(error, prototype)?;
    Ok(())
}

pub(super) fn decorate_argument_type(
    context: &mut NativeContext<'_>,
    error: RootId,
) -> Result<(), RootedError> {
    decorate_type_error(context, error, crate::modules::codes::INVALID_ARG_TYPE)
}

pub(crate) fn decorate_error(
    context: &mut NativeContext<'_>,
    error: RootId,
    code: Code,
) -> Result<(), RootedError> {
    decorate_coded_error(context, error, code, ErrorClass::Error, &[])
}

pub(crate) fn decorate_type_error(
    context: &mut NativeContext<'_>,
    error: RootId,
    code: Code,
) -> Result<(), RootedError> {
    decorate_coded_error(context, error, code, ErrorClass::TypeError, &[])
}

/// The `Code` whose text is `text`, for a code that arrives as a string.
pub(crate) fn code_named(text: &str) -> Option<Code> {
    Code::ALL.iter().copied().find(|code| code.as_str() == text)
}

/// A thrown Node error of `class` carrying `code`.
pub(crate) fn throw_coded(
    context: &mut NativeContext<'_>,
    class: ErrorClass,
    code: Code,
    message: &str,
) -> RootedError {
    match class.create(context, message).and_then(|error| {
        decorate_coded_error(context, error, code, class, &[])?;
        Ok(error)
    }) {
        Ok(error) => context.throw(error),
        Err(failure) => failure,
    }
}

/// A thrown `Error` carrying Node's `code`.
pub(crate) fn throw_coded_error(
    context: &mut NativeContext<'_>,
    code: Code,
    message: &str,
) -> RootedError {
    throw_coded(context, ErrorClass::Error, code, message)
}

/// A thrown `TypeError` carrying Node's `code`.
pub(crate) fn throw_coded_type_error(
    context: &mut NativeContext<'_>,
    code: Code,
    message: &str,
) -> RootedError {
    throw_coded(context, ErrorClass::TypeError, code, message)
}

pub(super) fn decorate_range_error(
    context: &mut NativeContext<'_>,
    error: RootId,
    code: Code,
) -> Result<(), RootedError> {
    decorate_coded_error(context, error, code, ErrorClass::RangeError, &[])
}

fn decorate_coded_error(
    context: &mut NativeContext<'_>,
    error: RootId,
    code: Code,
    class: ErrorClass,
    fields: &[(&str, RootId)],
) -> Result<(), RootedError> {
    let prototype = coded_error_prototype(context, code, class)?;
    context.set_prototype_rooted(error, prototype)?;
    // Node's variadic error constructor installs its code field before message.
    let message_key = context.string_rooted("message");
    let message = context.get_property_rooted(error, message_key)?;
    context.delete_property_rooted(error, message_key)?;
    let code = context.string_rooted(code.as_str());
    let key = context.string_rooted("code");
    install_members(
        context,
        error,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[code],
    )?;
    for &(name, value) in fields {
        let install_key = context.string_rooted(name);
        install_members(
            context,
            error,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    install_members(
        context,
        error,
        &[Member::Data(
            Key::Rooted(message_key),
            DataValue::Capture(0),
        )],
        Attrs::HIDDEN,
        &[message],
    )?;
    Ok(())
}

pub(crate) fn constructor(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.host_function_data()
}

/// A coded error's `toString()`: `${name} [${code}]: ${message}`.
pub(crate) fn to_string(
    context: &mut NativeContext<'_>,
    error: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let code = context.host_function_data()?;
    let name = get(context, error, "name")?;
    let name = context.to_string(name)?;
    let code = context.to_string(code)?;
    let message = get(context, error, "message")?;
    let message = context.to_string(message)?;
    Ok(context.string_rooted(&format!("{name} [{code}]: {message}")))
}

/// Project compiler-owned error source metadata for the original Node SDK policy.
pub(crate) fn source_positions(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let error = args.first().copied().unwrap_or(absent);
    if !context.is_object_rooted(error)? {
        let error = context.type_error_rooted("Error source positions require an object")?;
        return Err(context.throw(error));
    }
    let Some(position) = context.error_source_position_rooted(error)? else {
        return Ok(context.undefined());
    };
    let result = context.null_object_rooted()?;
    let source_line = context.string_rooted(position.source_line.as_deref().unwrap_or(""));
    let resource = match position.script_name {
        Some(name) => context.string_rooted(&name),
        None => context.undefined(),
    };
    let line = context.number(f64::from(position.line_number));
    let column = context.number(f64::from(position.column_number.saturating_sub(1)));
    for (name, value) in [
        ("sourceLine", source_line),
        ("scriptResourceName", resource),
        ("lineNumber", line),
        ("startColumn", column),
    ] {
        let install_key = context.string_rooted(name);
        install_members(
            context,
            result,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(result)
}

pub(crate) fn binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(
        context,
        "\0binding:errors",
        build_binding,
    )
}

fn build_binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    use crate::host::shared_vm::operation as op;
    let binding = context.object_rooted()?;
    for (name, operation) in [
        ("getErrorSourcePositions", op!("errorSourcePositions")),
        ("setSourceMapsEnabled", op!("errorSetSourceMapsEnabled")),
        (
            "triggerUncaughtException",
            op!("errorTriggerUncaughtException"),
        ),
    ] {
        let function = context.host_function_named(operation, name)?;
        let install_key = context.string_rooted(name);
        install_members(
            context,
            binding,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[function],
        )?;
    }
    let codes = context.object_rooted()?;
    for &(name, code) in super::node_protocol_constants::EXIT_CODES {
        let value = context.number(f64::from(code));
        let install_key = context.string_rooted(name);
        install_members(
            context,
            codes,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::of(&[Attr::Enumerable]),
            &[value],
        )?;
    }
    install_members(
        context,
        binding,
        &[Member::Data(Key::Name("exitCodes"), DataValue::Capture(0))],
        Attrs::of(&[Attr::Enumerable, Attr::Configurable]),
        &[codes],
    )?;
    Ok(binding)
}

/// `ErrorClass` and `ErrorPresentation` tags, in declaration order.
const ERROR_CLASSES: [ErrorClass; 3] = [
    ErrorClass::Error,
    ErrorClass::TypeError,
    ErrorClass::RangeError,
];
const ERROR_PRESENTATIONS: [ErrorPresentation; 2] = [
    ErrorPresentation::Direct,
    ErrorPresentation::HiddenStackFrames,
];

impl quench_runtime::snapshot::Snap for NodeErrorApi {
    fn snap(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        let Self { brand, prototypes } = self;
        writer.root(*brand)?;
        writer.len(prototypes.len());
        for (&(code, class, presentation), prototype) in prototypes {
            writer.len(
                Code::ALL
                    .iter()
                    .position(|candidate| *candidate == code)
                    .expect("listed code"),
            );
            writer.u8(ERROR_CLASSES
                .iter()
                .position(|candidate| *candidate == class)
                .expect("listed class") as u8);
            writer.u8(ERROR_PRESENTATIONS
                .iter()
                .position(|candidate| *candidate == presentation)
                .expect("listed presentation") as u8);
            writer.root(*prototype)?;
        }
        Ok(())
    }
    fn unsnap(
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<Self> {
        let brand = reader.root()?;
        let mut prototypes = std::collections::HashMap::new();
        for _ in 0..reader.len()? {
            let code = *Code::ALL
                .get(reader.len()?)
                .ok_or("invalid snapshot error code")?;
            let class = *ERROR_CLASSES
                .get(usize::from(reader.u8()?))
                .ok_or("invalid snapshot error class")?;
            let presentation = *ERROR_PRESENTATIONS
                .get(usize::from(reader.u8()?))
                .ok_or("invalid snapshot error presentation")?;
            prototypes.insert((code, class, presentation), reader.root()?);
        }
        Ok(Self { brand, prototypes })
    }
}

/// Node's source-map cache calls this internal engine hook after validating
/// the boolean option. Quench has no V8 source-map toggle, so the native hook
/// is intentionally inert while the JavaScript stack formatter remains in
/// control of stack presentation.
pub(crate) fn set_source_maps_enabled(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(context.undefined())
}

/// Node's internal errors binding routes Promise callback failures through the
/// same fatal-exception policy used by top-level unhandled Promise rejections.
pub(crate) fn trigger_uncaught_exception(
    context: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    super::process_fatal_exception_route::dispatch(context, this, args)?;
    Ok(context.undefined())
}

/// A coded error's brand getter (`kIsNodeError`): every coded error is one.
pub(crate) fn brand(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(context.boolean(true))
}

/// The constructor a plain coded error is made with.
#[derive(Clone, Copy)]
pub(crate) enum Plain {
    Error,
    TypeError,
    RangeError,
    SyntaxError,
}

/// An error of `class` saying `message` whose own enumerable `code` is `code`, the shape
/// `Object.assign(new class(message), { code })` makes; further fields may follow.
pub(crate) fn plain_coded(
    context: &mut NativeContext<'_>,
    class: Plain,
    code: Code,
    message: &str,
) -> Result<RootId, RootedError> {
    plain_text_coded(context, class, code.as_str(), message)
}

/// `plain_coded` for a code that is not a Node `Code`, such as an errno name.
pub(crate) fn plain_text_coded(
    context: &mut NativeContext<'_>,
    class: Plain,
    code: &str,
    message: &str,
) -> Result<RootId, RootedError> {
    let error = match class {
        Plain::Error => context.error_rooted(message),
        Plain::TypeError => context.type_error_rooted(message),
        Plain::RangeError => context.range_error_rooted(message),
        Plain::SyntaxError => context.syntax_error_rooted(message),
    }?;
    let code = context.string_rooted(code);
    install_members(
        context,
        error,
        &[Member::Data(Key::Name("code"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[code],
    )?;
    Ok(error)
}

/// `plain_coded`, thrown.
pub(crate) fn throw_plain_coded(
    context: &mut NativeContext<'_>,
    class: Plain,
    code: Code,
    message: &str,
) -> RootedError {
    throw_plain_text_coded(context, class, code.as_str(), message)
}

/// A plain `RangeError` carrying `ERR_OUT_OF_RANGE`, thrown.
pub(crate) fn throw_out_of_range(context: &mut NativeContext<'_>, message: &str) -> RootedError {
    throw_plain_coded(context, Plain::RangeError, crate::modules::codes::OUT_OF_RANGE, message)
}

/// `plain_text_coded`, thrown.
pub(crate) fn throw_plain_text_coded(
    context: &mut NativeContext<'_>,
    class: Plain,
    code: &str,
    message: &str,
) -> RootedError {
    match plain_text_coded(context, class, code, message) {
        Ok(error) => context.throw(error),
        Err(failure) => failure,
    }
}

/// Gives `error` its own enumerable `code` and throws it.
pub(crate) fn throw_with_code(
    context: &mut NativeContext<'_>,
    error: RootId,
    code: &str,
) -> RootedError {
    let code = context.string_rooted(code);
    match install_members(
        context,
        error,
        &[Member::Data(Key::Name("code"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[code],
    ) {
        Ok(()) => context.throw(error),
        Err(failure) => failure,
    }
}
