//! The primordials table and the inspect decorations: `inspect.custom`, `defaultOptions`,
//! colors and styles.

use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attr, Attrs, DataValue, Key, Member,
};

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
            let install_key = c.string_rooted(name);
            install_members(
                c,
                primordials,
                &[Member::Data(
                    Key::Rooted(install_key),
                    DataValue::Capture(0),
                )],
                Attrs::ENUMERABLE,
                &[value],
            )?;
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
        let install_key = c.string_rooted(name);
        install_members(
            c,
            primordials,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[symbol],
        )?;
    }
    let arguments = c.symbol_rooted(Some("customPromisifyArgs"));
    install_members(
        c,
        primordials,
        &[Member::Data(
            Key::Name("promisifyArgs"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[arguments],
    )
}

/// `defaultOptions`: a frozen object of the formatter's defaults.
fn define_default_options(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let defaults = c.object_rooted()?;
    for (name, value) in inspect::DEFAULT_OPTIONS {
        let value = match value {
            DefaultOption::Boolean(value) => c.boolean(value),
            DefaultOption::Number(value) => c.number(value),
        };
        let key = c.string_rooted(name);
        install_members(
            c,
            defaults,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::of(&[Attr::Writable, Attr::Enumerable]),
            &[value],
        )?;
    }
    c.prevent_extensions_rooted(defaults)?;
    install_members(
        c,
        primordials,
        &[Member::Data(
            Key::Name("defaultOptions"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[defaults],
    )
}

/// `colors`: each color's `[open, close]` pair, then the aliases that read through to it.
fn define_colors(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let colors = c.null_object_rooted()?;
    for &(name, open, close) in inspect::COLORS {
        let open = c.number(f64::from(open));
        let close = c.number(f64::from(close));
        let pair = c.array_rooted(&[open, close])?;
        let install_key = c.string_rooted(name);
        install_members(
            c,
            colors,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[pair],
        )?;
    }
    for &(alias, target) in inspect::COLOR_ALIASES {
        define_color_alias(c, colors, alias, target)?;
    }
    install_members(
        c,
        primordials,
        &[Member::Data(Key::Name("colors"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[colors],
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
    let getter = function_with(
        c,
        crate::host::shared_vm::operation!("utilColorAliasGet"),
        "get",
        target,
    )?;
    let setter = function_with(
        c,
        crate::host::shared_vm::operation!("utilColorAliasSet"),
        "set",
        target,
    )?;
    let descriptor = c.null_object_rooted()?;
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("get"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[getter],
    )?;
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("set"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[setter],
    )?;
    let yes = c.boolean(true);
    let no = c.boolean(false);
    install_members(
        c,
        descriptor,
        &[Member::Data(
            Key::Name("configurable"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("enumerable"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[no],
    )?;
    let key = c.string_rooted(alias);
    c.define_property_descriptor_rooted(colors, key, descriptor)?;
    Ok(())
}

/// `styles`: each style name mapped to its color name.
fn define_styles(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let styles = c.null_object_rooted()?;
    for &(name, color) in inspect::STYLES {
        let color = c.string_rooted(color);
        let install_key = c.string_rooted(name);
        install_members(
            c,
            styles,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[color],
        )?;
    }
    install_members(
        c,
        primordials,
        &[Member::Data(Key::Name("styles"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[styles],
    )
}

/// `codesWarned`, `debugImpls` and the formatter `inspect` function.
fn define_inspect_state(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let warned = c.null_object_rooted()?;
    install_members(
        c,
        primordials,
        &[Member::Data(
            Key::Name("codesWarned"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[warned],
    )?;
    let debug = c.null_object_rooted()?;
    install_members(
        c,
        primordials,
        &[Member::Data(Key::Name("debugImpls"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[debug],
    )?;
    let inspect_function = function(
        c,
        crate::host::shared_vm::operation!("utilInspect"),
        "inspect",
    )?;
    install_members(
        c,
        primordials,
        &[Member::Data(Key::Name("inspect"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[inspect_function],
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
    install_members(
        c,
        inspect_function,
        &[Member::Data(Key::Name("custom"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[custom],
    )?;
    define_defaults_accessor(c, inspect_function)?;
    for name in ["colors", "styles"] {
        let table = get(c, primordials, name)?;
        let install_key = c.string_rooted(name);
        install_members(
            c,
            inspect_function,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[table],
        )?;
    }
    Ok(inspect_function)
}

/// `inspect.defaultOptions`: an accessor over the primordial defaults, neither enumerable nor
/// configurable.
fn define_defaults_accessor(
    c: &mut Context<'_>,
    inspect_function: RootId,
) -> Result<(), RootedError> {
    let getter = function(
        c,
        crate::host::shared_vm::operation!("utilInspectDefaultsGet"),
        "get",
    )?;
    let setter = function(
        c,
        crate::host::shared_vm::operation!("utilInspectDefaultsSet"),
        "set",
    )?;
    let descriptor = c.null_object_rooted()?;
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("get"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[getter],
    )?;
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("set"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[setter],
    )?;
    let no = c.boolean(false);
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("enumerable"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[no],
    )?;
    install_members(
        c,
        descriptor,
        &[Member::Data(
            Key::Name("configurable"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[no],
    )?;
    let key = c.string_rooted("defaultOptions");
    c.define_property_descriptor_rooted(inspect_function, key, descriptor)?;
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
