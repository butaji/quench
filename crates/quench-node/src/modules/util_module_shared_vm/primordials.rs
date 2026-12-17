//! The primordials table and the inspect decorations: `inspect.custom`, `defaultOptions`,
//! colors and styles.

use super::*;
use crate::host::shared_vm::operation;
use crate::modules::event_target_shared_vm::{install_members, Attr, Attrs, Key, Member};
use crate::modules::host_members::{define_data, define_value};

/// The original values the formatter reads and the inspect tables, before the module.
pub(crate) fn build_primordials(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let primordials = c.null_object_rooted()?;
    define_primordial_globals(c, primordials)?;
    define_symbols(c, primordials)?;
    define_default_options(c, primordials)?;
    define_colors(c, primordials)?;
    define_styles(c, primordials)?;
    define_inspect_state(c, primordials)?;
    Ok(primordials)
}

/// The intrinsics read by path from the global object, in table order.
fn define_primordial_globals(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        for &(name, path) in inspect::PRIMORDIALS {
            let mut value = global;
            for segment in path {
                value = get(c, value, segment)?;
            }
            define_value(c, primordials, name, value, Attrs::ENUMERABLE)?;
        }
        Ok(())
    })
}

/// `custom`, `promisifyCustom` and `promisifyArgs`: the symbols the inspector and promisify share.
fn define_symbols(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let symbol_for = get(c, primordials, "symbolFor")?;
    let undefined = c.undefined();
    for (name, key) in [
        ("custom", inspect::INSPECT_CUSTOM),
        ("promisifyCustom", PROMISIFY_CUSTOM),
    ] {
        let key = c.string_rooted(key);
        let symbol = c.call_rooted(symbol_for, undefined, &[key])?;
        define_value(c, primordials, name, symbol, Attrs::ENUMERABLE)?;
    }
    let arguments = promisify_args_symbol(c)?;
    define_data(
        c,
        primordials,
        &[(Key::Name("promisifyArgs"), arguments)],
        Attrs::ENUMERABLE,
    )
}

/// The `customPromisifyArgs` symbol, one per realm, made on its first need by `util` or `fs`.
pub(crate) fn promisify_args_symbol(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(symbol) = crate::modules::js::node_state(c)
        .borrow()
        .intrinsics
        .promisify_args
    {
        return Ok(symbol);
    }
    let symbol = c.symbol_rooted(Some("customPromisifyArgs"));
    let symbol = c.retain(symbol)?;
    crate::modules::js::node_state(c)
        .borrow_mut()
        .intrinsics
        .promisify_args = Some(symbol);
    Ok(symbol)
}

/// `Symbol.for('nodejs.util.promisify.custom')`, from the realm's own `Symbol`: a registered
/// symbol is the same whoever asks, so `fs` takes it without building `util`.
pub(crate) fn promisify_custom_symbol(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        let symbol = get(c, global, "Symbol")?;
        let symbol_for = get(c, symbol, "for")?;
        let key = c.string_rooted(PROMISIFY_CUSTOM);
        let undefined = c.undefined();
        c.call_rooted(symbol_for, undefined, &[key])
    })
}

/// `defaultOptions`: a frozen object of the formatter's defaults.
fn define_default_options(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let defaults = c.object_rooted()?;
    for (name, value) in inspect::DEFAULT_OPTIONS {
        let value = match value {
            DefaultOption::Boolean(value) => c.boolean(value),
            DefaultOption::Number(value) => c.number(value),
        };
        define_value(
            c,
            defaults,
            name,
            value,
            Attrs::of(&[Attr::Writable, Attr::Enumerable]),
        )?;
    }
    c.prevent_extensions_rooted(defaults)?;
    define_data(
        c,
        primordials,
        &[(Key::Name("defaultOptions"), defaults)],
        Attrs::ENUMERABLE,
    )
}

/// `colors`: each color's `[open, close]` pair, then the aliases that read through to it.
fn define_colors(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let colors = c.null_object_rooted()?;
    for &(name, open, close) in inspect::COLORS {
        let open = c.number(f64::from(open));
        let close = c.number(f64::from(close));
        let pair = c.array_rooted(&[open, close])?;
        define_value(c, colors, name, pair, Attrs::ENUMERABLE)?;
    }
    for &(alias, target) in inspect::COLOR_ALIASES {
        define_color_alias(c, colors, alias, target)?;
    }
    define_data(
        c,
        primordials,
        &[(Key::Name("colors"), colors)],
        Attrs::ENUMERABLE,
    )
}

/// One color alias: an accessor that reads and writes `this[target]`.
fn define_color_alias(
    c: &mut Context<'_>,
    colors: RootId,
    alias: &str,
    target: &str,
) -> Result<(), RootedError> {
    let target = c.string_rooted(target);
    let getter = function_with(c, operation!("utilColorAliasGet"), "get", target)?;
    let setter = function_with(c, operation!("utilColorAliasSet"), "set", target)?;
    let key = c.string_rooted(alias);
    install_members(
        c,
        colors,
        &[Member::AccessorValues {
            key: Key::Rooted(key),
            get: Some(0),
            set: Some(1),
        }],
        Attrs::CONFIGURABLE,
        &[getter, setter],
    )?;
    Ok(())
}

/// `styles`: each style name mapped to its color name.
fn define_styles(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let styles = c.null_object_rooted()?;
    for &(name, color) in inspect::STYLES {
        let color = c.string_rooted(color);
        define_value(c, styles, name, color, Attrs::ENUMERABLE)?;
    }
    define_data(
        c,
        primordials,
        &[(Key::Name("styles"), styles)],
        Attrs::ENUMERABLE,
    )
}

/// `codesWarned`, `debugImpls` and the formatter `inspect` function.
fn define_inspect_state(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let warned = c.null_object_rooted()?;
    define_data(
        c,
        primordials,
        &[(Key::Name("codesWarned"), warned)],
        Attrs::ENUMERABLE,
    )?;
    let debug = c.null_object_rooted()?;
    define_data(
        c,
        primordials,
        &[(Key::Name("debugImpls"), debug)],
        Attrs::ENUMERABLE,
    )?;
    let inspect_function = function(c, operation!("utilInspect"), "inspect")?;
    define_data(
        c,
        primordials,
        &[(Key::Name("inspect"), inspect_function)],
        Attrs::ENUMERABLE,
    )
}

/// `inspect.custom`, `inspect.defaultOptions`, `inspect.colors` and `inspect.styles`. Returns
/// the decorated inspect function.
pub(super) fn decorate_inspect(
    c: &mut Context<'_>,
    primordials: RootId,
) -> Result<RootId, RootedError> {
    let inspect_function = get(c, primordials, "inspect")?;
    let custom = get(c, primordials, "custom")?;
    define_data(
        c,
        inspect_function,
        &[(Key::Name("custom"), custom)],
        Attrs::ENUMERABLE,
    )?;
    define_defaults_accessor(c, inspect_function)?;
    for name in ["colors", "styles"] {
        let table = get(c, primordials, name)?;
        define_value(c, inspect_function, name, table, Attrs::ENUMERABLE)?;
    }
    Ok(inspect_function)
}

/// `inspect.defaultOptions`: an accessor over the primordial defaults, neither enumerable nor
/// configurable.
fn define_defaults_accessor(
    c: &mut Context<'_>,
    inspect_function: RootId,
) -> Result<(), RootedError> {
    let getter = function(c, operation!("utilInspectDefaultsGet"), "get")?;
    let setter = function(c, operation!("utilInspectDefaultsSet"), "set")?;
    let key = c.string_rooted("defaultOptions");
    install_members(
        c,
        inspect_function,
        &[Member::AccessorValues {
            key: Key::Rooted(key),
            get: Some(0),
            set: Some(1),
        }],
        Attrs::of(&[]),
        &[getter, setter],
    )?;
    Ok(())
}

/// `inspect.defaultOptions` getter.
pub(crate) fn inspect_defaults_get(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    inspect::primordial(c, "defaultOptions")
}

/// `inspect.defaultOptions = options`: `validateObject`, then `Object.assign`.
pub(crate) fn inspect_defaults_set(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = arg(c, args, 0);
    if type_of(c, options) != ValueType::Object {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, options, "options", "Object",
        )?);
    }
    let defaults = inspect::primordial(c, "defaultOptions")?;
    for key in c.enumerable_own_keys_rooted(options, true, true)? {
        let value = c.get_property_rooted(options, key)?;
        c.set_property_rooted(defaults, key, value, defaults)?;
    }
    Ok(defaults)
}

/// A color alias getter: `this[target]`.
pub(crate) fn color_alias_get(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let target = c.host_function_data()?;
    c.get_property_rooted(this, target)
}

/// A color alias setter: `this[target] = value`.
pub(crate) fn color_alias_set(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let target = c.host_function_data()?;
    let value = arg(c, args, 0);
    c.set_property_rooted(this, target, value, this)?;
    Ok(c.undefined())
}
