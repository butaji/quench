//! The primordials table and the inspect decorations: `inspect.custom`, `defaultOptions`,
//! colors and styles.

use super::*;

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
            define(c, primordials, name, value)?;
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
        define(c, primordials, name, symbol)?;
    }
    let arguments = c.symbol_rooted(Some("customPromisifyArgs"));
    define(c, primordials, "promisifyArgs", arguments)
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
        c.define_data_property_rooted(defaults, key, value, true, true, false)?;
    }
    c.prevent_extensions_rooted(defaults)?;
    define(c, primordials, "defaultOptions", defaults)
}

/// `colors`: each color's `[open, close]` pair, then the aliases that read through to it.
fn define_colors(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let colors = c.null_object_rooted()?;
    for &(name, open, close) in inspect::COLORS {
        let open = c.number(f64::from(open));
        let close = c.number(f64::from(close));
        let pair = c.array_rooted(&[open, close])?;
        define(c, colors, name, pair)?;
    }
    for &(alias, target) in inspect::COLOR_ALIASES {
        define_color_alias(c, colors, alias, target)?;
    }
    define(c, primordials, "colors", colors)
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
    define(c, descriptor, "get", getter)?;
    define(c, descriptor, "set", setter)?;
    let yes = c.boolean(true);
    let no = c.boolean(false);
    define(c, descriptor, "configurable", yes)?;
    define(c, descriptor, "enumerable", no)?;
    let key = c.string_rooted(alias);
    c.define_property_descriptor_rooted(colors, key, descriptor)?;
    Ok(())
}

/// `styles`: each style name mapped to its color name.
fn define_styles(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let styles = c.null_object_rooted()?;
    for &(name, color) in inspect::STYLES {
        let color = c.string_rooted(color);
        define(c, styles, name, color)?;
    }
    define(c, primordials, "styles", styles)
}

/// `codesWarned`, `debugImpls` and the formatter `inspect` function.
fn define_inspect_state(c: &mut Context<'_>, primordials: RootId) -> Result<(), RootedError> {
    let warned = c.null_object_rooted()?;
    define(c, primordials, "codesWarned", warned)?;
    let debug = c.null_object_rooted()?;
    define(c, primordials, "debugImpls", debug)?;
    let inspect_function = function(
        c,
        crate::host::shared_vm::operation!("utilInspect"),
        "inspect",
    )?;
    define(c, primordials, "inspect", inspect_function)
}

/// `inspect.custom`, `inspect.defaultOptions`, `inspect.colors` and `inspect.styles`. Returns
/// the decorated inspect function.
pub(super) fn decorate_inspect(
    c: &mut Context<'_>,
    primordials: RootId,
) -> Result<RootId, RootedError> {
    let inspect_function = get(c, primordials, "inspect")?;
    let custom = get(c, primordials, "custom")?;
    define(c, inspect_function, "custom", custom)?;
    define_defaults_accessor(c, inspect_function)?;
    for name in ["colors", "styles"] {
        let table = get(c, primordials, name)?;
        define(c, inspect_function, name, table)?;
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
    define(c, descriptor, "get", getter)?;
    define(c, descriptor, "set", setter)?;
    let no = c.boolean(false);
    define(c, descriptor, "enumerable", no)?;
    define(c, descriptor, "configurable", no)?;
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
