//! The native table of `internalBinding('buffer')`: each binding key with its private
//! operation and how node_buffer.cc registers it, and the binding object built from them.
use crate::modules::host_members::{define_data, define_value};
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::*;
use crate::host::shared_vm::{marked_operation, MarkedOperation};

/// How node_buffer.cc's `Initialize` registers a native, which decides its `name`.
#[derive(Clone, Copy)]
enum Registration {
    /// `SetMethod`: named after its binding key.
    Method,
    /// `SetFastMethod`: a V8 fast-API function, which is anonymous.
    Fast,
}

/// The natives, by binding key, private operation and registration.
const NATIVES: &[(&str, MarkedOperation, Registration)] = &[
    (
        "atob",
        marked_operation!("bufferBindingAtob"),
        Registration::Method,
    ),
    (
        "btoa",
        marked_operation!("bufferBindingBtoa"),
        Registration::Method,
    ),
    (
        "byteLengthUtf8",
        marked_operation!("bufferBindingByteLengthUtf8"),
        Registration::Fast,
    ),
    (
        "copy",
        marked_operation!("bufferBindingCopy"),
        Registration::Fast,
    ),
    (
        "compare",
        marked_operation!("bufferBindingCompare"),
        Registration::Fast,
    ),
    (
        "compareOffset",
        marked_operation!("bufferBindingCompareOffset"),
        Registration::Method,
    ),
    (
        "fill",
        marked_operation!("bufferBindingFill"),
        Registration::Method,
    ),
    (
        "indexOfBuffer",
        marked_operation!("bufferBindingIndexOfBuffer"),
        Registration::Method,
    ),
    (
        "indexOfNumber",
        marked_operation!("bufferBindingIndexOfNumber"),
        Registration::Fast,
    ),
    (
        "indexOfString",
        marked_operation!("bufferBindingIndexOfString"),
        Registration::Method,
    ),
    (
        "copyArrayBuffer",
        marked_operation!("bufferBindingCopyArrayBuffer"),
        Registration::Fast,
    ),
    (
        "createUnsafeArrayBuffer",
        marked_operation!("bufferBindingCreateUnsafeArrayBuffer"),
        Registration::Method,
    ),
    (
        "arrayBufferAlignedOffset",
        marked_operation!("bufferBindingArrayBufferAlignedOffset"),
        Registration::Method,
    ),
    (
        "swap16",
        marked_operation!("bufferBindingSwap16"),
        Registration::Fast,
    ),
    (
        "swap32",
        marked_operation!("bufferBindingSwap32"),
        Registration::Fast,
    ),
    (
        "swap64",
        marked_operation!("bufferBindingSwap64"),
        Registration::Fast,
    ),
    (
        "isUtf8",
        marked_operation!("bufferBindingIsUtf8"),
        Registration::Method,
    ),
    (
        "isAscii",
        marked_operation!("bufferBindingIsAscii"),
        Registration::Method,
    ),
    (
        "isLatin1",
        marked_operation!("bufferBindingIsLatin1"),
        Registration::Method,
    ),
    (
        "mask",
        marked_operation!("bufferBindingMask"),
        Registration::Fast,
    ),
    (
        "stringLengthUtf8",
        marked_operation!("bufferBindingStringLengthUtf8"),
        Registration::Fast,
    ),
    (
        "asciiSlice",
        marked_operation!("bufferBindingAsciiSlice"),
        Registration::Method,
    ),
    (
        "base64Slice",
        marked_operation!("bufferBindingBase64Slice"),
        Registration::Method,
    ),
    (
        "base64urlSlice",
        marked_operation!("bufferBindingBase64urlSlice"),
        Registration::Method,
    ),
    (
        "latin1Slice",
        marked_operation!("bufferBindingLatin1Slice"),
        Registration::Method,
    ),
    (
        "hexSlice",
        marked_operation!("bufferBindingHexSlice"),
        Registration::Method,
    ),
    (
        "ucs2Slice",
        marked_operation!("bufferBindingUcs2Slice"),
        Registration::Method,
    ),
    (
        "utf8Slice",
        marked_operation!("bufferBindingUtf8Slice"),
        Registration::Method,
    ),
    (
        "base64Write",
        marked_operation!("bufferBindingBase64Write"),
        Registration::Method,
    ),
    (
        "base64urlWrite",
        marked_operation!("bufferBindingBase64urlWrite"),
        Registration::Method,
    ),
    (
        "hexWrite",
        marked_operation!("bufferBindingHexWrite"),
        Registration::Method,
    ),
    (
        "ucs2Write",
        marked_operation!("bufferBindingUcs2Write"),
        Registration::Method,
    ),
    (
        "asciiWriteStatic",
        marked_operation!("bufferBindingAsciiWrite"),
        Registration::Fast,
    ),
    (
        "latin1WriteStatic",
        marked_operation!("bufferBindingLatin1Write"),
        Registration::Fast,
    ),
    (
        "utf8WriteStatic",
        marked_operation!("bufferBindingUtf8Write"),
        Registration::Fast,
    ),
    (
        "setDetachKey",
        marked_operation!("bufferBindingSetDetachKey"),
        Registration::Method,
    ),
];

pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::modules::js::memo(c, "\0binding:buffer", |c| {
        c.with_startup_intrinsics(|c| {
            let binding = c.object_rooted()?;
            let global = c.global_root()?;
            let array_buffer = c.get_named_property_rooted(global, "ArrayBuffer")?;
            for &(name, operation, registration) in NATIVES {
                let display = match registration {
                    Registration::Method => name,
                    Registration::Fast => "",
                };
                let function =
                    c.host_function_named_with_data(operation.id(), display, array_buffer)?;
                {
                    define_value(c, binding, name, function, Attrs::ENUMERABLE)?;
                }
            }
            let max_length = c.number(MAX_LENGTH as f64);
            define_data(
                c,
                binding,
                &[(Key::Name("kMaxLength"), max_length)],
                Attrs::ENUMERABLE,
            )?;
            let max_string_length = c.number(Context::MAX_STRING_CODE_UNITS as f64);
            define_data(
                c,
                binding,
                &[(Key::Name("kStringMaxLength"), max_string_length)],
                Attrs::ENUMERABLE,
            )?;
            Ok(binding)
        })
    })
}

/// Defines each native of `NATIVES` on the binding, bound to the `ArrayBuffer` constructor.
fn define_natives(
    c: &mut Context<'_>,
    binding: RootId,
    array_buffer: RootId,
) -> Result<(), RootedError> {
    for &(name, operation, registration) in NATIVES {
        let display = match registration {
            Registration::Method => name,
            Registration::Fast => "",
        };
        let function = c.host_function_named_with_data(operation.id(), display, array_buffer)?;
        let member_key = c.string_rooted(name);
        define_data(
            c,
            binding,
            &[(Key::Rooted(member_key), function)],
            Attrs::ENUMERABLE,
        )?;
    }
    Ok(())
}

/// Defines the `kMaxLength` and `kStringMaxLength` limits on the binding.
fn define_limits(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    let max_length = c.number(MAX_LENGTH as f64);
    define_data(
        c,
        binding,
        &[(Key::Name("kMaxLength"), max_length)],
        Attrs::ENUMERABLE,
    )?;
    let max_string_length = c.number(Context::MAX_STRING_CODE_UNITS as f64);
    define_data(
        c,
        binding,
        &[(Key::Name("kStringMaxLength"), max_string_length)],
        Attrs::ENUMERABLE,
    )
}
