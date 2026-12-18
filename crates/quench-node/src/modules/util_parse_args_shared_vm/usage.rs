//! The checks `parseArgs` makes of strict tokens, and the errors they raise.
use super::*;
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::node_errors_shared_vm::ensure_built;

struct Message(Vec<u16>);

impl Message {
    fn new(text: &str) -> Self {
        Self(text.encode_utf16().collect())
    }
    fn text(&mut self, text: &str) {
        self.0.extend(text.encode_utf16());
    }
    fn value(&mut self, c: &mut Context<'_>, value: RootId) -> Result<(), RootedError> {
        self.0.extend(c.to_string_code_units(value)?);
        Ok(())
    }
    fn property(
        &mut self,
        c: &mut Context<'_>,
        object: RootId,
        name: &str,
    ) -> Result<(), RootedError> {
        let value = get(c, object, name)?;
        self.value(c, value)
    }
    fn finish(self, c: &mut Context<'_>) -> RootId {
        c.string_units_rooted(&self.0)
    }
}

fn parse_error(
    c: &mut Context<'_>,
    code: Code,
    message: RootId,
) -> Result<RootedError, RootedError> {
    let error = c.type_error_rooted("")?;
    c.set_named_property_rooted(error, quench_runtime::static_name!("message"), message)?;
    crate::modules::node_errors_shared_vm::decorate_type_error(c, error, code)?;
    Ok(c.throw(error))
}

fn unknown_option(
    c: &mut Context<'_>,
    raw: RootId,
    allow_positionals: bool,
) -> Result<RootedError, RootedError> {
    // Node builds the suggestion (including toJSON effects) before interpolating
    // the raw option into the main message.
    let json = if allow_positionals {
        Some(c.stringify_json_rooted(raw)?)
    } else {
        None
    };
    let mut message = Message::new("Unknown option '");
    message.value(c, raw)?;
    message.text("'");
    if let Some(json) = json {
        message.text(". To specify a positional argument starting with a '-', place it at the end of the command after '--', as in '-- ");
        message.value(c, json)?;
    }
    let message = message.finish(c);
    parse_error(c, crate::modules::codes::PARSE_ARGS_UNKNOWN_OPTION, message)
}

/// The error for a positional the command does not take.
pub(super) fn unexpected_positional(
    c: &mut Context<'_>,
    token: RootId,
) -> Result<RootedError, RootedError> {
    let mut message = Message::new("Unexpected argument '");
    message.property(c, token, "value")?;
    message.text("'. This command does not take positional arguments");
    let message = message.finish(c);
    parse_error(
        c,
        crate::modules::codes::PARSE_ARGS_UNEXPECTED_POSITIONAL,
        message,
    )
}

/// The name of a token as configured: a `no-` negation of a boolean option names that option.
fn known_name(
    c: &mut Context<'_>,
    op: Operations,
    options: RootId,
    token: RootId,
    allow_negative: bool,
    allow_positionals: bool,
) -> Result<RootId, RootedError> {
    let name = get(c, token, "name")?;
    if op.own(c, options, name)? {
        return Ok(name);
    }
    let negative = allow_negative && op.starts(c, name, "no-")?;
    let name = if negative {
        op.slice(c, name, NEGATION_PREFIX_LENGTH, None)?
    } else {
        name
    };
    let known = negative && op.own(c, options, name)?;
    let boolean = if known {
        let kind = op.option(c, options, name, "type")?;
        text_is(c, kind, "boolean")?
    } else {
        false
    };
    if !boolean {
        let raw = get(c, token, "rawName")?;
        return Err(unknown_option(c, raw, allow_positionals)?);
    }
    Ok(name)
}

/// The option's label in errors: `-s, --name`, with the short form when it has one.
fn option_label(
    c: &mut Context<'_>,
    op: Operations,
    options: RootId,
    name: RootId,
) -> Result<RootId, RootedError> {
    let short = op.option(c, options, name, "short")?;
    let mut label = Message::new("");
    if c.truthy_rooted(short)? {
        label.text("-");
        label.value(c, short)?;
        label.text(", ");
    }
    label.text("--");
    label.value(c, name)?;
    Ok(label.finish(c))
}

/// `Option '<label><suffix>`: an invalid value for an option.
fn option_value_error(
    c: &mut Context<'_>,
    label: RootId,
    suffix: &str,
) -> Result<RootedError, RootedError> {
    let message = affix(c, "Option '", label, suffix)?;
    parse_error(
        c,
        crate::modules::codes::PARSE_ARGS_INVALID_OPTION_VALUE,
        message,
    )
}

/// An option's value must match its type: a string needs one, a boolean takes none.
pub(super) fn check_usage(
    c: &mut Context<'_>,
    op: Operations,
    options: RootId,
    token: RootId,
    allow_negative: bool,
    allow_positionals: bool,
) -> Result<(), RootedError> {
    let name = known_name(c, op, options, token, allow_negative, allow_positionals)?;
    let label = option_label(c, op, options, name)?;
    let kind = op.option(c, options, name, "type")?;
    if text_is(c, kind, "string")? {
        let value = get(c, token, "value")?;
        if c.string_code_units(value)?.is_none() {
            return Err(option_value_error(c, label, " <value>' argument missing")?);
        }
    }
    if text_is(c, kind, "boolean")? {
        let value = get(c, token, "value")?;
        ensure_built(is_nullish(c, value), || {
            option_value_error(c, label, "' does not take an argument")})?;
    }
    Ok(())
}

pub(super) fn check_ambiguous(
    c: &mut Context<'_>,
    op: Operations,
    token: RootId,
) -> Result<(), RootedError> {
    let inline = get(c, token, "inlineValue")?;
    if c.truthy_rooted(inline)? {
        return Ok(());
    }
    let value = get(c, token, "value")?;
    if is_nullish(c, value) || !length_above(c, value, 1.0)? {
        return Ok(());
    }
    let first = op.char_at(c, value, 0)?;
    if !text_is(c, first, "-")? {
        return Ok(());
    }
    let example = ambiguity_example(c, op, token)?;
    let mut message = Message::new("Option '");
    message.property(c, token, "rawName")?;
    message.text("' argument is ambiguous.\nDid you forget to specify the option argument for '");
    message.property(c, token, "rawName")?;
    message.text("'?\nTo specify an option argument starting with a dash use ");
    message.value(c, example)?;
    message.text(".");
    let message = message.finish(c);
    Err(parse_error(
        c,
        crate::modules::codes::PARSE_ARGS_INVALID_OPTION_VALUE,
        message,
    )?)
}

/// The example spelling of an option whose value starts with a dash, quoted in the message.
fn ambiguity_example(
    c: &mut Context<'_>,
    op: Operations,
    token: RootId,
) -> Result<RootId, RootedError> {
    let raw = get(c, token, "rawName")?;
    let mut example = Message::new("'");
    if op.starts(c, raw, "--")? {
        example.property(c, token, "rawName")?;
        example.text("=-XYZ'");
    } else {
        example.text("--");
        example.property(c, token, "name")?;
        example.text("=-XYZ' or '");
        example.property(c, token, "rawName")?;
        example.text("-XYZ'");
    }
    Ok(example.finish(c))
}

pub(super) fn store_option(
    c: &mut Context<'_>,
    op: Operations,
    token: RootId,
    options: RootId,
    values: RootId,
    allow_negative: bool,
) -> Result<(), RootedError> {
    let mut name = get(c, token, "name")?;
    let mut value = get(c, token, "value")?;
    if text_is(c, name, "__proto__")? {
        return Ok(());
    }
    if allow_negative && op.starts(c, name, "no-")? && undefined(c, value) {
        name = op.slice(c, name, NEGATION_PREFIX_LENGTH, None)?;
        c.assign_named_property_rooted(token, quench_runtime::static_name!("name"), name)?;
        value = c.boolean(false);
    }
    let value = if is_nullish(c, value) {
        c.boolean(true)
    } else {
        value
    };
    let multiple = op.option(c, options, name, "multiple")?;
    if c.truthy_rooted(multiple)? {
        let existing = c.get_property_rooted(values, name)?;
        if c.truthy_rooted(existing)? {
            op.push(c, existing, value)?;
        } else {
            let array = c.array_rooted(&[value])?;
            c.set_property_rooted(values, name, array, values)?;
        }
    } else {
        c.set_property_rooted(values, name, value, values)?;
    }
    Ok(())
}
