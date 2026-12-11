//! The `inspect.colors` cache of style codes that `styleText` fills on first use.

use super::*;

/// The call-site roots the color cache reads.
#[derive(Clone, Copy)]
pub(super) struct CachedStyle {
    pub(super) data: RootId,
    pub(super) inspect: RootId,
    pub(super) format: RootId,
    pub(super) text: RootId,
}

/// The styled text the cache decides, or `None` when the full path must run.
pub(super) fn cached_style_text(
    context: &mut NativeContext<'_>,
    validate: RootId,
    cached: CachedStyle,
    format_text: &Option<String>,
    units: &Option<Vec<u16>>,
) -> Result<Option<RootId>, RootedError> {
    if context.truthy_rooted(validate)? {
        return Ok(None);
    }
    let (Some(format_text), Some(units)) = (format_text, units) else {
        return Ok(None);
    };
    let cache = style_cache(context, cached.data, cached.inspect)?;
    if format_text == "none" {
        return Ok(Some(cached.text));
    }
    let style = cached_style(context, cache, cached.format, format_text)?;
    Ok(style.map(|style| context.string_units_rooted(&style.apply(units))))
}

/// `inspect.colors` as Node's cache of style codes, filled on first use.
fn style_cache(
    context: &mut NativeContext<'_>,
    data: RootId,
    inspect: RootId,
) -> Result<RootId, RootedError> {
    let existing = get(context, data, "1")?;
    if !is_nullish(context, existing) {
        return Ok(existing);
    }
    let cache = context.null_object_rooted()?;
    set(context, data, "1", cache)?;
    let colors = get(context, inspect, "colors")?;
    for key in context.own_keys_rooted(colors)? {
        if context.string_text(key)?.is_some() {
            cache_color(context, colors, cache, key)?;
        }
    }
    Ok(cache)
}

fn cache_color(
    context: &mut NativeContext<'_>,
    colors: RootId,
    cache: RootId,
    key: RootId,
) -> Result<(), RootedError> {
    let value = context.get_property_rooted(colors, key)?;
    if !context.truthy_rooted(value)? {
        return Ok(());
    }
    let style = codes(context, value)?;
    let open = context.string_units_rooted(&style.open);
    let close = context.string_units_rooted(&style.close);
    let keep = context.boolean(style.keep_close);
    let snapshot = context.array_rooted(&[open, close, keep])?;
    context.set_property_rooted(cache, key, snapshot, cache)?;
    Ok(())
}

/// The cached style of `format`, or the hex style it spells when it is not cached.
fn cached_style(
    context: &mut NativeContext<'_>,
    cache: RootId,
    format: RootId,
    format_text: &str,
) -> Result<Option<Style>, RootedError> {
    let cached = context.get_property_rooted(cache, format)?;
    if is_nullish(context, cached) {
        return Ok(hex(format_text));
    }
    let open = get(context, cached, "0")?;
    let close = get(context, cached, "1")?;
    let keep = get(context, cached, "2")?;
    Ok(Some(Style {
        open: context.string_code_units(open)?.unwrap_or_default(),
        close: context.string_code_units(close)?.unwrap_or_default(),
        keep_close: context.truthy_rooted(keep)?,
    }))
}
