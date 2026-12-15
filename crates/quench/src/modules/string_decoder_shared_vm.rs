//! `node:string_decoder` in Rust (lib/string_decoder.js) over the native decoder state.
use super::string_decoder_codec::{DecoderState, ENCODINGS, Layout, StringTooLong};
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, DataValue, Key, Member, Method, MethodData, install_members,
};
use crate::modules::js::{Context, node_state};
use crate::modules::node_errors_shared_vm::{Plain, throw_plain_coded};
use quench_runtime::{RootId, RootedError};
pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    const CACHE_KEY: &str = "\0binding:string_decoder";
    let shared = node_state(c);
    if let Some(value) = shared.borrow().apis.builtin_cache.get(CACHE_KEY).copied() {
        return Ok(value);
    }
    let binding = c.object_rooted()?;
    define_layout(c, binding)?;
    let encodings = ENCODINGS
        .iter()
        .map(|name| c.string_rooted(name))
        .collect::<Vec<_>>();
    let encodings = c.array_rooted(&encodings)?;
    install_members(
        c,
        binding,
        &[Member::Data(Key::Name("encodings"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[encodings],
    )?;
    install_members(c, binding, &DECODER_FUNCTIONS, Attrs::ENUMERABLE, &[])?;
    let retained = c.retain(binding)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CACHE_KEY.to_owned(), retained);
    Ok(binding)
}

/// The layout constants a binding exports: the offsets and sizes of the native decoder state.
fn define_layout(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    for (name, number) in [
        ("kIncompleteCharactersStart", Layout::INCOMPLETE_START),
        ("kIncompleteCharactersEnd", Layout::INCOMPLETE_END),
        ("kMissingBytes", Layout::MISSING),
        ("kBufferedBytes", Layout::BUFFERED),
        ("kEncodingField", Layout::ENCODING),
        ("kNumFields", Layout::SIZE),
        ("kSize", Layout::SIZE),
    ] {
        let value = c.number(number as f64);
        let install_key = c.string_rooted(name);
        install_members(
            c,
            binding,
            &[Member::Data(Key::Rooted(install_key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(())
}

/// The `decode` and `flush` functions a binding exports, each named after its key.
const DECODER_FUNCTIONS: [Member; 2] = [
    Member::method(
        "decode",
        crate::host::shared_vm::marked_operation!("stringDecoderDecode"),
        MethodData::Plain,
    ),
    Member::method(
        "flush",
        crate::host::shared_vm::marked_operation!("stringDecoderFlush"),
        MethodData::Plain,
    ),
];

fn invalid_state(c: &mut Context<'_>) -> Result<RootedError, RootedError> {
    let error = c.type_error_rooted("Invalid StringDecoder native state")?;
    Ok(c.throw(error))
}
fn state(c: &mut Context<'_>, root: RootId) -> Result<DecoderState, RootedError> {
    let Some(bytes) = c.view_bytes_rooted(root) else {
        return Err(invalid_state(c)?);
    };
    let Some(state) = DecoderState::from_bytes(&bytes) else {
        return Err(invalid_state(c)?);
    };
    Ok(state)
}
fn finish(
    c: &mut Context<'_>,
    root: RootId,
    state: &DecoderState,
    result: Result<Vec<u16>, StringTooLong>,
) -> Result<RootId, RootedError> {
    // The same Core-owned bytes exposed by lastChar/lastNeed/lastTotal are the
    // decoder state; there is no second WeakMap or synthetic field ledger.
    // `state` read these bytes from the view, so the view holds them: they are written back
    // in place, as stores of its elements would.
    let written = c.with_buffer_bytes_mut_rooted(root, |bytes| {
        bytes
            .get_mut(..state.0.len())
            .map(|target| target.copy_from_slice(&state.0))
    });
    if written.flatten().is_none() {
        return Err(invalid_state(c)?);
    }
    match result {
        Ok(units) => Ok(c.string_units_rooted(&units)),
        Err(_) => {
            let message = format!(
                "Cannot create a string longer than 0x{:x} characters",
                super::string_decoder_codec::MAX_STRING_BYTES
            );
            Err(throw_plain_coded(
                c,
                Plain::Error,
                crate::modules::codes::STRING_TOO_LONG,
                &message,
            ))
        }
    }
}
pub(crate) fn decode(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(&root) = args.first() else {
        return Err(invalid_state(c)?);
    };
    let Some(&input_root) = args.get(1) else {
        return Err(invalid_state(c)?);
    };
    let mut state = state(c, root)?;
    let Some(input) = c.view_bytes_rooted(input_root) else {
        return Err(invalid_state(c)?);
    };
    let result = state.decode(&input);
    finish(c, root, &state, result)
}
pub(crate) fn flush(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(&root) = args.first() else {
        return Err(invalid_state(c)?);
    };
    let mut state = state(c, root)?;
    let result = state.flush();
    finish(c, root, &state, result)
}

/// The cache key of the decoders' native-state symbol.
const STATE_SYMBOL_KEY: &str = "\0node/string_decoder/kNativeDecoder";

/// `kNativeDecoder`: the private-by-convention key of a decoder's native state buffer.
fn state_symbol(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    if let Some(symbol) = shared
        .borrow()
        .apis
        .builtin_cache
        .get(STATE_SYMBOL_KEY)
        .copied()
    {
        return Ok(symbol);
    }
    let symbol = c.symbol_rooted(Some("kNativeDecoder"));
    let symbol = c.retain(symbol)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(STATE_SYMBOL_KEY.to_owned(), symbol);
    Ok(symbol)
}

/// The `length` of `decoder.text(buf, offset)`: its two parameters.
const TEXT_PARAMETER_COUNT: u8 = 2;

/// `decoder.write`, `decoder.end` and `decoder.text`, each with its `length`.
const DECODER_METHODS: [Member; 3] = [
    Member::Method(
        Method::named(
            "write",
            crate::host::shared_vm::marked_operation!("stringDecoderWrite"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "end",
            crate::host::shared_vm::marked_operation!("stringDecoderEnd"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "text",
            crate::host::shared_vm::marked_operation!("stringDecoderText"),
            MethodData::Plain,
        )
        .with_length(TEXT_PARAMETER_COUNT),
    ),
];

/// `lastChar`, `lastNeed` and `lastTotal`: read-only accessors on the decoder's prototype. Each
/// getter is named `get`, and its data is its index in this table.
const FIELD_GETTERS: [Member; 3] = [
    field_getter("lastChar", 0.0),
    field_getter("lastNeed", 1.0),
    field_getter("lastTotal", 2.0),
];

/// A getter of a decoder field, with no setter.
const fn field_getter(name: &'static str, index: f64) -> Member {
    Member::Accessor(Accessor {
        key: Key::Name(name),
        getter: crate::host::shared_vm::marked_operation!("stringDecoderField"),
        setter: None,
        getter_data: MethodData::Index(index),
        setter_data: MethodData::Plain,
        naming: AccessorName::Bare,
    })
}

/// `StringDecoder.length`: one.
const LENGTH_ONE: [Member; 1] = [Member::Data(Key::Name("length"), DataValue::Number(1.0))];

/// `node:string_decoder` (lib/string_decoder.js): `{ StringDecoder }`.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let class = c.host_constructor_named(
        crate::host::shared_vm::operation!("stringDecoderConstruct"),
        "StringDecoder",
    )?;
    install_members(c, class, &LENGTH_ONE, Attrs::CONFIGURABLE, &[])?;
    let prototype = c.get_named_property_rooted(class, "prototype")?;
    install_members(c, prototype, &DECODER_METHODS, Attrs::ENUMERABLE, &[])?;
    install_members(c, prototype, &FIELD_GETTERS, Attrs::ENUMERABLE, &[])?;
    let module = c.object_rooted()?;
    install_members(
        c,
        module,
        &[Member::Data(Key::Name("StringDecoder"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[class],
    )?;
    Ok(module)
}

/// The TypeError `StringDecoder.call(receiver)` throws when `receiver` cannot take `encoding`.
fn encoding_assignment_error(
    c: &mut Context<'_>,
    this: RootId,
) -> Result<RootedError, RootedError> {
    let message = match c.value_type_rooted(this) {
        Some(quench_runtime::ValueType::Undefined) => {
            "Cannot set properties of undefined (setting 'encoding')".to_owned()
        }
        Some(quench_runtime::ValueType::Null) => {
            "Cannot set properties of null (setting 'encoding')".to_owned()
        }
        _ => {
            let kind = super::assert_shared_vm::type_of(c, this);
            format!(
                "Cannot create property 'encoding' on {kind} '{}'",
                c.to_string(this)?
            )
        }
    };
    let error = c.type_error_rooted(&message)?;
    Ok(c.throw(error))
}

/// The canonical name `new StringDecoder(encoding)` decodes with; `None` when Node rejects it.
fn encoding_name(
    c: &mut Context<'_>,
    encoding: RootId,
) -> Result<Option<&'static str>, RootedError> {
    match c.value_type_rooted(encoding) {
        Some(quench_runtime::ValueType::Undefined | quench_runtime::ValueType::Null) => {
            Ok(Some("utf8"))
        }
        _ => {
            let text = c.to_string(encoding)?;
            if text.is_empty() {
                Ok(Some("utf8"))
            } else {
                Ok(super::buffer_codec::canonical_encoding(&text))
            }
        }
    }
}

/// The TypeError `new StringDecoder(encoding)` throws for an encoding Node does not know.
fn unknown_encoding_error(
    c: &mut Context<'_>,
    encoding: RootId,
) -> Result<RootedError, RootedError> {
    let text = c.to_string(encoding)?;
    let error = c.type_error_rooted(&format!("Unknown encoding: {text}"))?;
    super::node_errors_shared_vm::decorate_type_error(
        c,
        error,
        crate::modules::codes::UNKNOWN_ENCODING,
    )?;
    Ok(c.throw(error))
}

/// `new StringDecoder(encoding)`, or the function called on a receiver it initializes
/// (`StringDecoder.call(object)`); strict code's bare call has none to set `encoding` on.
pub(crate) fn construct(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let called = c.new_target_rooted().is_none();
    if called && !c.is_object_rooted(this)? {
        return Err(encoding_assignment_error(c, this)?);
    }
    let encoding = args.first().copied().unwrap_or_else(|| c.undefined());
    let Some(name) = encoding_name(c, encoding)? else {
        return Err(unknown_encoding_error(c, encoding)?);
    };
    let name_root = c.string_rooted(name);
    install_members(
        c,
        this,
        &[Member::Data(Key::Name("encoding"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[name_root],
    )?;
    let mut bytes = [0; Layout::SIZE];
    bytes[Layout::ENCODING] = ENCODINGS
        .iter()
        .position(|candidate| *candidate == name)
        .unwrap_or_default() as u8;
    let state = super::buffer_shared_vm::from_bytes(c, &bytes)?;
    let key = state_symbol(c)?;
    let state_member = Member::Data(Key::Rooted(key), DataValue::Capture(0));
    install_members(c, this, &[state_member], Attrs::ENUMERABLE, &[state])?;
    Ok(if called { c.undefined() } else { this })
}

fn native_state(c: &mut Context<'_>, this: RootId) -> Result<RootId, RootedError> {
    let key = state_symbol(c)?;
    let state = if c.is_object_rooted(this)? {
        c.get_property_rooted(this, key)?
    } else {
        c.undefined()
    };
    if !c.truthy_rooted(state)? {
        let error = c.type_error_rooted("Value of \"this\" must be of type StringDecoder")?;
        super::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::INVALID_THIS,
        )?;
        return Err(c.throw(error));
    }
    Ok(state)
}

/// `decoder.write(buf)`.
pub(crate) fn write(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = args.first().copied().unwrap_or_else(|| c.undefined());
    if c.value_type_rooted(input) == Some(quench_runtime::ValueType::String) {
        return Ok(input);
    }
    if !c.has_builtin_brand_rooted(input, quench_runtime::BuiltinBrand::ArrayBufferView)? {
        return Err(super::util_shared_vm::argument_type_error_with_expected(
            c,
            input,
            "buf",
            "an instance of Buffer, TypedArray, or DataView",
        )?);
    }
    let state = native_state(c, this)?;
    let undefined = c.undefined();
    decode(c, undefined, &[state, input])
}

/// `decoder.end(buf)`.
pub(crate) fn end(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let mut text = Vec::new();
    if let Some(&input) = args.first().filter(|input| {
        c.rooted_value(**input)
            .is_some_and(|value| !value.is_undefined())
    }) {
        let written = write(c, this, &[input])?;
        text = c.string_code_units(written)?.unwrap_or_default();
    }
    let state = native_state(c, this)?;
    let buffered = c
        .with_view_bytes_rooted(state, |bytes| bytes[Layout::BUFFERED])
        .unwrap_or_default();
    if buffered > 0 {
        let undefined = c.undefined();
        let flushed = flush(c, undefined, &[state])?;
        text.extend(c.string_code_units(flushed)?.unwrap_or_default());
    }
    Ok(c.string_units_rooted(&text))
}

/// `decoder.text(buf, offset)`: forgets the partial character, then writes `buf.slice(offset)`.
pub(crate) fn text(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = native_state(c, this)?;
    c.with_buffer_bytes_mut_rooted(state, |bytes| {
        bytes[Layout::MISSING] = 0;
        bytes[Layout::BUFFERED] = 0;
    });
    let undefined = c.undefined();
    let input = args.first().copied().unwrap_or(undefined);
    let offset = args.get(1).copied().unwrap_or(undefined);
    let slice = c.get_named_property_rooted(input, "slice")?;
    let sliced = c.call_rooted(slice, input, &[offset])?;
    write(c, this, &[sliced])
}

/// `lastChar`, `lastNeed` and `lastTotal`, by their index in that order.
pub(crate) fn field(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let index = c.to_number(data)? as usize;
    let key = state_symbol(c)?;
    let state = c.get_property_rooted(this, key)?;
    let field = |c: &mut Context<'_>, offset: usize| {
        c.with_view_bytes_rooted(state, |bytes| f64::from(bytes[offset]))
            .unwrap_or_default()
    };
    match index {
        0 => {
            let subarray = c.get_named_property_rooted(state, "subarray")?;
            let start = c.number(Layout::INCOMPLETE_START as f64);
            let end = c.number(Layout::INCOMPLETE_END as f64);
            c.call_rooted(subarray, state, &[start, end])
        }
        1 => {
            let missing = field(c, Layout::MISSING);
            Ok(c.number(missing))
        }
        _ => {
            let total = field(c, Layout::BUFFERED) + field(c, Layout::MISSING);
            Ok(c.number(total))
        }
    }
}
