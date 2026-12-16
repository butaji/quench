//! `getConstructorName` and `addPrototypeProperties`: the name a value's prototype chain gives
//! it, and the non-method prototype properties `showHidden` shows with it.

use super::inspector::inspect_value;
use super::tables::BUILT_IN_OBJECTS;
use super::*;

/// How many prototype layers above a value `addPrototypeProperties` reads.
const PROTOTYPE_LAYERS: usize = 3;

impl Inspector {
    /// `getConstructorName`: the first constructor on the chain the value is an instance of,
    /// `None` for a null prototype, or the internal name with its prototype's.
    /// With `showHidden`, `proto_props` collects the prototype properties
    /// `addPrototypeProperties` writes.
    pub(super) fn constructor_name(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
        proto_props: &mut Option<Vec<String>>,
    ) -> Result<Option<String>, RootedError> {
        let constructor_key = c.string_rooted("constructor");
        let mut object = value;
        let mut first_prototype = None;
        loop {
            if let Some(name) = named_constructor(c, value, object, constructor_key)? {
                let first_is_object = is_first_prototype(c, first_prototype, object)?;
                if let Some(output) = proto_props.as_mut() {
                    if !(first_is_object && BUILT_IN_OBJECTS.contains(&name.as_str())) {
                        let start = first_prototype.unwrap_or(value);
                        self.add_prototype_properties(c, value, start, recurse_times, output)?;
                    }
                }
                return Ok(Some(name));
            }
            object = c.prototype_rooted(object)?;
            if first_prototype.is_none() {
                first_prototype = Some(object);
            }
            if type_of(c, object) == ValueType::Null {
                break;
            }
        }
        let first_prototype = first_prototype.expect("the loop reads at least one prototype");
        if type_of(c, first_prototype) == ValueType::Null {
            return Ok(None);
        }
        self.prototype_label(c, value, first_prototype, recurse_times, proto_props)
    }

    /// The internal name of an unnamed chain, with the name its prototype's constructor gives.
    fn prototype_label(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        first_prototype: RootId,
        recurse_times: usize,
        proto_props: &mut Option<Vec<String>>,
    ) -> Result<Option<String>, RootedError> {
        let internal = match c.constructor_name_rooted(value)? {
            Some(name) => c.to_string(name)?,
            None => "Object".to_owned(),
        };
        if self.options.depth_exceeded(recurse_times) {
            return Ok(Some(format!("{internal} <Complex prototype>")));
        }
        match self.constructor_name(c, first_prototype, recurse_times + 1, proto_props)? {
            Some(prototype) => Ok(Some(format!("{internal} <{prototype}>"))),
            None => {
                let mut options = self.options;
                options.custom_inspect = false;
                options.depth = Some(-1.0);
                let prototype = inspect_value(c, first_prototype, options)?;
                Ok(Some(format!("{internal} <{prototype}>")))
            }
        }
    }

    /// `addPrototypeProperties`: the non-method properties of up to three prototypes above
    /// `main`, before a built-in one, that `main` does not shadow.
    pub(super) fn add_prototype_properties(
        &mut self,
        c: &mut Context<'_>,
        main: RootId,
        start: RootId,
        recurse_times: usize,
        output: &mut Vec<String>,
    ) -> Result<(), RootedError> {
        let constructor_key = c.string_rooted("constructor");
        let mut object = start;
        let mut seen_keys: Vec<RootId> = Vec::new();
        let mut keys: Vec<RootId> = Vec::new();
        for depth in 0..PROTOTYPE_LAYERS {
            if depth != 0 || c.strict_equal_rooted(main, object)? {
                match layer_above(c, object, constructor_key)? {
                    Some(prototype) => object = prototype,
                    None => return Ok(()),
                }
            }
            if depth != 0 {
                seen_keys.append(&mut keys);
            }
            keys = c.own_keys_rooted(object)?;
            self.seen.push(main);
            self.push_layer_properties(c, main, object, &keys, &seen_keys, recurse_times, output)?;
            self.seen.pop();
        }
        Ok(())
    }

    /// One layer's properties: those of `object` that `main` does not own, that no nearer
    /// layer (`seen_keys`) lists, and that are not methods.
    fn push_layer_properties(
        &mut self,
        c: &mut Context<'_>,
        main: RootId,
        object: RootId,
        keys: &[RootId],
        seen_keys: &[RootId],
        recurse_times: usize,
        output: &mut Vec<String>,
    ) -> Result<(), RootedError> {
        for &key in keys {
            if c.string_text(key)?.as_deref() == Some("constructor")
                || c.own_property_fields_rooted(main, key)?.is_some()
                || is_shadowed(c, seen_keys, key)?
            {
                continue;
            }
            let Some(fields) = c.own_property_fields_rooted(object, key)? else {
                continue;
            };
            if fields
                .value
                .is_some_and(|value| type_of(c, value) == ValueType::Function)
            {
                continue;
            }
            let text =
                self.format_described(c, recurse_times, key, Extras::Object, fields, main)?;
            output.push(if self.options.colors {
                format!("\u{1b}[2m{text}\u{1b}[22m")
            } else {
                text
            });
        }
        Ok(())
    }
}

/// The name of `object`'s own constructor when it is a named function `value` is an instance
/// of.
fn named_constructor(
    c: &mut Context<'_>,
    value: RootId,
    object: RootId,
    constructor_key: RootId,
) -> Result<Option<String>, RootedError> {
    let Some(constructor) = c
        .own_property_fields_rooted(object, constructor_key)?
        .and_then(|fields| fields.value)
    else {
        return Ok(None);
    };
    if type_of(c, constructor) != ValueType::Function {
        return Ok(None);
    }
    let name = get(c, constructor, "name")?;
    let name = c.to_string(name)?;
    if name.is_empty() || !c.instance_of_rooted(value, constructor).unwrap_or(false) {
        return Ok(None);
    }
    Ok(Some(name))
}

/// The prototype above `object` that `addPrototypeProperties` reads: `None` at the end of the
/// chain, or where that prototype's constructor is a built-in one.
fn layer_above(
    c: &mut Context<'_>,
    object: RootId,
    constructor_key: RootId,
) -> Result<Option<RootId>, RootedError> {
    let prototype = c.prototype_rooted(object)?;
    if type_of(c, prototype) == ValueType::Null {
        return Ok(None);
    }
    if let Some(constructor) = c
        .own_property_fields_rooted(prototype, constructor_key)?
        .and_then(|fields| fields.value)
    {
        if type_of(c, constructor) == ValueType::Function {
            let name = get(c, constructor, "name")?;
            if BUILT_IN_OBJECTS.contains(&c.to_string(name)?.as_str()) {
                return Ok(None);
            }
        }
    }
    Ok(Some(prototype))
}

/// Whether `object` is the value's first prototype (the constructor found there is built in
/// by name only when reached through it).
fn is_first_prototype(
    c: &mut Context<'_>,
    first_prototype: Option<RootId>,
    object: RootId,
) -> Result<bool, RootedError> {
    match first_prototype {
        Some(first) => c.strict_equal_rooted(first, object),
        None => Ok(false),
    }
}

/// Whether a nearer layer already lists `key`.
fn is_shadowed(
    c: &mut Context<'_>,
    seen_keys: &[RootId],
    key: RootId,
) -> Result<bool, RootedError> {
    for &seen in seen_keys {
        if c.strict_equal_rooted(seen, key)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `value` is its own constructor's prototype (`value.constructor.prototype === value`).
pub(super) fn is_prototype_object(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    let constructor = get(c, value, "constructor")?;
    if !c.truthy_rooted(constructor)? {
        return Ok(false);
    }
    let prototype = get(c, constructor, "prototype")?;
    c.strict_equal_rooted(prototype, value)
}
