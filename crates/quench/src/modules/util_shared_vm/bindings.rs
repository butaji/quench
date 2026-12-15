//! Node's internal bindings over the shared VM: `util`, `symbols` and `types`.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::functions;
use quench_runtime::BuiltinBrand;

/// Cache the genuine internal key binding in Core-owned private formatter data.
pub(crate) fn key_binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(
        context,
        "\0binding:util",
        build_key_binding,
    )
}

// Node src/env_properties.h: PER_ISOLATE_PRIVATE_SYMBOL_PROPERTIES.
// Every entry is a distinct host-private primitive. The cached util binding
// owns the table's roots for this environment; repeat consumers share identity.
const PRIVATE_SYMBOL_PROPERTIES: &[(&str, &str)] = &[
    ("arrow_message_private_symbol", "node:arrowMessage"),
    (
        "contextify_context_private_symbol",
        "node:contextify:context",
    ),
    ("decorated_private_symbol", "node:decorated"),
    (
        "empty_context_frame_sentinel_symbol",
        "node:empty_context_frame_sentinel",
    ),
    (
        "ffi_pointer_address_private_symbol",
        "node:ffi:pointer_address",
    ),
    ("transfer_mode_private_symbol", "node:transfer_mode"),
    (
        "host_defined_option_symbol",
        "node:host_defined_option_symbol",
    ),
    (
        "js_transferable_wrapper_private_symbol",
        "node:js_transferable_wrapper",
    ),
    (
        "entry_point_module_private_symbol",
        "node:entry_point_module",
    ),
    (
        "entry_point_promise_private_symbol",
        "node:entry_point_promise",
    ),
    ("module_source_private_symbol", "node:module_source"),
    (
        "module_export_names_private_symbol",
        "node:module_export_names",
    ),
    (
        "module_circular_visited_private_symbol",
        "node:module_circular_visited",
    ),
    ("module_export_private_symbol", "node:module_export"),
    (
        "module_first_parent_private_symbol",
        "node:module_first_parent",
    ),
    (
        "module_last_parent_private_symbol",
        "node:module_last_parent",
    ),
    ("napi_type_tag", "node:napi:type_tag"),
    ("napi_wrapper", "node:napi:wrapper"),
    (
        "untransferable_object_private_symbol",
        "node:untransferableObject",
    ),
    ("exit_info_private_symbol", "node:exit_info_private_symbol"),
    ("promise_trace_id", "node:promise_trace_id"),
    (
        "source_map_data_private_symbol",
        "node:source_map_data_private_symbol",
    ),
];

/// The constants of `internalBinding('util')`, in Node's order.
const KEY_CONSTANTS: &[(&str, u32)] = &[
    ("kPending", 0),
    ("kFulfilled", 1),
    ("kRejected", K_REJECTED),
    ("kExiting", 0),
    ("kExitCode", 1),
    ("kHasExitCode", 2),
    ("ALL_PROPERTIES", 0),
    ("ONLY_WRITABLE", ONLY_WRITABLE),
    ("ONLY_ENUMERABLE", ONLY_ENUMERABLE),
    ("ONLY_CONFIGURABLE", ONLY_CONFIGURABLE),
    ("SKIP_STRINGS", SKIP_STRINGS),
    ("SKIP_SYMBOLS", SKIP_SYMBOLS),
    ("kDisallowCloneAndTransfer", 0),
    ("kTransferable", 1),
    ("kCloneable", 2),
];

fn build_key_binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    define_inspection_functions(context, binding)?;
    define_proxy_and_host_functions(context, binding)?;
    define_private_symbols(context, binding)?;
    define_key_constants(context, binding)?;
    Ok(binding)
}

/// The functions of `internalBinding('util')`, each backed by its host operation.
/// The value-inspection functions of `internalBinding('util')`, each backed by its host operation.
fn define_inspection_functions(
    context: &mut NativeContext<'_>,
    binding: RootId,
) -> Result<(), RootedError> {
    functions(
        context,
        binding,
        &[
            (
                "guessHandleType",
                crate::host::shared_vm::marked_operation!("utilGuessHandleType"),
            ),
            (
                "getConstructorName",
                crate::host::shared_vm::marked_operation!("utilConstructorName"),
            ),
            (
                "getCallSites",
                crate::host::shared_vm::marked_operation!("utilGetCallSites"),
            ),
            (
                "getCallerLocation",
                crate::host::shared_vm::marked_operation!("utilGetCallerLocation"),
            ),
            (
                "getOwnNonIndexProperties",
                crate::host::shared_vm::marked_operation!("utilOwnNonIndexProperties"),
            ),
            (
                "getPromiseDetails",
                crate::host::shared_vm::marked_operation!("utilPromiseDetails"),
            ),
        ],
    )?;
    Ok(())
}

/// The proxy, preview, promise and module functions of `internalBinding('util')`.
fn define_proxy_and_host_functions(
    context: &mut NativeContext<'_>,
    binding: RootId,
) -> Result<(), RootedError> {
    functions(
        context,
        binding,
        &[
            (
                "getProxyDetails",
                crate::host::shared_vm::marked_operation!("utilProxyDetails"),
            ),
            (
                "previewEntries",
                crate::host::shared_vm::marked_operation!("utilPreviewEntries"),
            ),
            (
                "getExternalValue",
                crate::host::shared_vm::marked_operation!("utilExternalValue"),
            ),
            (
                "markPromiseAsHandled",
                crate::host::shared_vm::marked_operation!("utilMarkPromiseHandled"),
            ),
            (
                "defineLazyProperties",
                crate::host::shared_vm::marked_operation!("utilDefineLazyProperties"),
            ),
            (
                "isInsideNodeModules",
                crate::host::shared_vm::marked_operation!("utilIsInsideNodeModules"),
            ),
        ],
    )?;
    Ok(())
}

/// `privateSymbols`: one distinct host-private symbol per `PRIVATE_SYMBOL_PROPERTIES` entry.
fn define_private_symbols(
    context: &mut NativeContext<'_>,
    binding: RootId,
) -> Result<(), RootedError> {
    let symbols = context.object_rooted()?;
    for &(name, description) in PRIVATE_SYMBOL_PROPERTIES {
        let key = context.string_rooted(name);
        let symbol = context.private_symbol_rooted(Some(description));
        install_members(
            context,
            symbols,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[symbol],
        )?;
    }
    let key = context.string_rooted("privateSymbols");
    install_members(
        context,
        binding,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[symbols],
    )?;
    Ok(())
}

/// `constants`: the promise states, exit codes, property filters and transfer modes.
fn define_key_constants(
    context: &mut NativeContext<'_>,
    binding: RootId,
) -> Result<(), RootedError> {
    let constants = context.object_rooted()?;
    for &(name, number) in KEY_CONSTANTS {
        let key = context.string_rooted(name);
        let value = context.number(f64::from(number));
        install_members(
            context,
            constants,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    let key = context.string_rooted("constants");
    install_members(
        context,
        binding,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[constants],
    )?;
    Ok(())
}

/// Messaging hooks use realm-owned unique symbols, never registry aliases.
pub(crate) fn symbols_binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(
        context,
        "\0binding:symbols",
        build_symbols_binding,
    )
}

fn build_symbols_binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    let owner = crate::modules::net_reference_shared_vm::owner_symbol(context)?;
    let key = context.string_rooted("owner_symbol");
    install_members(
        context,
        binding,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[owner],
    )?;
    let key = context.string_rooted("async_id_symbol");
    let async_id = context.symbol_rooted(Some("async_id_symbol"));
    install_members(
        context,
        binding,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[async_id],
    )?;
    for name in [
        "messaging_deserialize_symbol",
        "messaging_transfer_symbol",
        "messaging_clone_symbol",
        "messaging_transfer_list_symbol",
    ] {
        let key = context.string_rooted(name);
        let symbol = context.symbol_rooted(Some(name));
        install_members(
            context,
            binding,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[symbol],
        )?;
    }
    Ok(binding)
}

pub(crate) fn types_binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(
        context,
        "\0binding:types",
        build_types_binding,
    )
}

// node_types.cc's raw native slot predicates, in its export order.
const NATIVE_BRANDS: &[BuiltinBrand] = &[
    BuiltinBrand::ArgumentsObject,
    BuiltinBrand::ArrayBuffer,
    BuiltinBrand::AsyncFunction,
    BuiltinBrand::BigIntObject,
    BuiltinBrand::BooleanObject,
    BuiltinBrand::Date,
    BuiltinBrand::External,
    BuiltinBrand::GeneratorFunction,
    BuiltinBrand::GeneratorObject,
    BuiltinBrand::Map,
    BuiltinBrand::MapIterator,
    BuiltinBrand::ModuleNamespaceObject,
    BuiltinBrand::NativeError,
    BuiltinBrand::NumberObject,
    BuiltinBrand::Promise,
    BuiltinBrand::Proxy,
    BuiltinBrand::RegExp,
    BuiltinBrand::Set,
    BuiltinBrand::SetIterator,
    BuiltinBrand::SharedArrayBuffer,
    BuiltinBrand::StringObject,
    BuiltinBrand::SymbolObject,
    BuiltinBrand::WeakMap,
    BuiltinBrand::WeakSet,
    BuiltinBrand::AnyArrayBuffer,
    BuiltinBrand::BoxedPrimitive,
];

fn build_types_binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let types = context.object_rooted()?;
    for brand in NATIVE_BRANDS {
        define_native_predicate(context, types, brand)?;
    }
    Ok(types)
}

/// The `util.types` predicate of one native brand, under the name `TYPES` gives it.
fn define_native_predicate(
    context: &mut NativeContext<'_>,
    types: RootId,
    brand: &BuiltinBrand,
) -> Result<(), RootedError> {
    let (index, &(name, _)) = crate::modules::util_module_shared_vm::TYPES
        .iter()
        .enumerate()
        .find(|(_, (_, candidate))| candidate == brand)
        .expect("native type predicate brand");
    let data = context.number(index as f64);
    let predicate = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("utilTypeCheck"),
        "",
        data,
    )?;
    let key = context.string_rooted(name);
    install_members(
        context,
        types,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[predicate],
    )?;
    Ok(())
}
