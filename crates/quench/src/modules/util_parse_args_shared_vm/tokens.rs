//! The tokenizer: `parseArgs`'s walk over the arguments, one token per option or positional.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// The walk over the arguments: the operations, the token list being built, the arguments not
/// yet read and the options the parse knows.
#[derive(Clone, Copy)]
struct Walk {
    op: Operations,
    tokens: RootId,
    remaining: RootId,
    options: RootId,
}

/// The parse of `args`: every argument becomes an option, a value, a terminator or a positional.
pub(super) fn tokenize(
    c: &mut Context<'_>,
    op: Operations,
    args: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let tokens = c.array_rooted(&[])?;
    let remaining = op.call(c, "arraySlice", args, &[])?;
    let walk = Walk {
        op,
        tokens,
        remaining,
        options,
    };
    let mut index = -1.0;
    let mut grouped = 0_usize;
    while length_above(c, remaining, 0.0)? {
        let arg = op.call(c, "arrayShift", remaining, &[])?;
        let next = get(c, remaining, "0")?;
        let position = c.number(advance(&mut index, &mut grouped));
        if text_is(c, arg, "--")? {
            push_terminator(c, walk, position)?;
            break;
        }
        match push_argument(c, walk, next, arg, position)? {
            Consumed::Nothing => {}
            Consumed::NextArgument => index += 1.0,
            Consumed::Flags(count) => grouped = count,
        }
    }
    Ok(tokens)
}

/// Turns one argument (not the terminator) into its token or tokens.
fn push_argument(
    c: &mut Context<'_>,
    walk: Walk,
    next: RootId,
    arg: RootId,
    position: RootId,
) -> Result<Consumed, RootedError> {
    let op = walk.op;
    if lone_short(c, op, arg)? {
        let short = op.char_at(c, arg, 1)?;
        let long = op.find_long(c, walk.options, short)?;
        return push_option(c, walk, next, long, arg, position);
    }
    if short_group(c, op, arg, walk.options)? {
        return Ok(Consumed::Flags(expand_short_group(c, walk, arg)?));
    }
    if short_value(c, op, arg, walk.options)? {
        push_short_value(c, walk, arg, position)?;
    } else if long_form(c, op, arg, false)? {
        let long = op.slice(c, arg, LONG_PREFIX_LENGTH, None)?;
        return push_option(c, walk, next, long, arg, position);
    } else if long_form(c, op, arg, true)? {
        push_inline_long(c, walk, arg, position)?;
    } else {
        let token = positional(c, position, arg)?;
        op.push(c, walk.tokens, token)?;
    }
    Ok(Consumed::Nothing)
}

/// The position of the next argument. An argument expanded from a short group shares the
/// position of the group.
fn advance(index: &mut f64, grouped: &mut usize) -> f64 {
    if *grouped > 0 {
        *grouped -= 1;
    } else {
        *index += 1.0;
    }
    *index
}

/// `--`: its token, then every argument left as a positional.
fn push_terminator(c: &mut Context<'_>, walk: Walk, position: RootId) -> Result<(), RootedError> {
    let token = c.object_rooted()?;
    let kind = c.string_rooted("option-terminator");
    install_members(
        c,
        token,
        &[Member::Data(Key::Name("kind"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[kind],
    )?;
    install_members(
        c,
        token,
        &[Member::Data(Key::Name("index"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[position],
    )?;
    walk.op.push(c, walk.tokens, token)?;
    let state = c.null_object_rooted()?;
    install_members(
        c,
        state,
        &[Member::Data(Key::Name("index"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[position],
    )?;
    let callback = c.host_function_with_data(
        crate::host::shared_vm::operation!("utilParseArgsPositional"),
        state,
    )?;
    let positionals = walk.op.call(c, "arrayMap", walk.remaining, &[callback])?;
    let push = get(c, walk.op.0, "arrayPush")?;
    let receiver = c.undefined();
    walk.op.call(
        c,
        "reflectApply",
        receiver,
        &[push, walk.tokens, positionals],
    )?;
    Ok(())
}

/// What an argument consumes beyond its own position: nothing, the next argument as its value,
/// or the flags of an expanded short group.
enum Consumed {
    Nothing,
    NextArgument,
    Flags(usize),
}

/// An option token for `long`, which takes the next argument as its value when it takes one.
fn push_option(
    c: &mut Context<'_>,
    walk: Walk,
    next: RootId,
    long: RootId,
    raw: RootId,
    position: RootId,
) -> Result<Consumed, RootedError> {
    let Walk {
        op,
        tokens,
        remaining,
        options,
    } = walk;
    let mut value = c.undefined();
    let mut inline = None;
    if op.string_type(c, options, long)? && !is_nullish(c, next) {
        value = op.call(c, "arrayShift", remaining, &[])?;
        inline = Some(false);
    }
    let token = option_token(c, long, raw, position, value, inline)?;
    op.push(c, tokens, token)?;
    Ok(if is_nullish(c, value) {
        Consumed::Nothing
    } else {
        Consumed::NextArgument
    })
}

/// `-xVALUE`: a short option with its value attached.
fn push_short_value(
    c: &mut Context<'_>,
    walk: Walk,
    arg: RootId,
    position: RootId,
) -> Result<(), RootedError> {
    let short = walk.op.char_at(c, arg, 1)?;
    let long = walk.op.find_long(c, walk.options, short)?;
    let value = walk.op.slice(c, arg, SHORT_OPTION_LENGTH, None)?;
    let raw = affix(c, "-", short, "")?;
    let token = option_token(c, long, raw, position, value, Some(true))?;
    walk.op.push(c, walk.tokens, token)
}

/// `--name=VALUE`: a long option with its value after the equals sign.
fn push_inline_long(
    c: &mut Context<'_>,
    walk: Walk,
    arg: RootId,
    position: RootId,
) -> Result<(), RootedError> {
    let equal = c.string_rooted("=");
    let equal_index = walk.op.call(c, "stringIndexOf", arg, &[equal])?;
    let long = walk
        .op
        .slice(c, arg, LONG_PREFIX_LENGTH, Some(equal_index))?;
    let start = c.to_number(equal_index)? + 1.0;
    let value = walk.op.slice(c, arg, start as usize, None)?;
    let raw = affix(c, "--", long, "")?;
    let token = option_token(c, long, raw, position, value, Some(true))?;
    walk.op.push(c, walk.tokens, token)
}

/// `-abc`: each flag as its own `-x` token, unshifted in place of the group. Returns how many
/// flags it expanded to.
fn expand_short_group(c: &mut Context<'_>, walk: Walk, arg: RootId) -> Result<usize, RootedError> {
    let expanded = c.array_rooted(&[])?;
    let mut offset = 1_usize;
    while push_flag(c, walk, arg, offset, expanded)? {
        offset += 1;
    }
    unshift_flags(c, walk, expanded)?;
    let length = get(c, expanded, "length")?;
    Ok(c.to_number(length)? as usize)
}

/// One flag of a short group at `offset`: a `-x` token, or the group's rest as the value of
/// a flag that takes one. Reports whether the group continues past this flag.
fn push_flag(
    c: &mut Context<'_>,
    walk: Walk,
    arg: RootId,
    offset: usize,
    expanded: RootId,
) -> Result<bool, RootedError> {
    let op = walk.op;
    let length = get(c, arg, "length")?;
    let current = c.number(offset as f64);
    if !c.greater_than_rooted(length, current)? {
        return Ok(false);
    }
    let short = op.char_at(c, arg, offset)?;
    let long = op.find_long(c, walk.options, short)?;
    let string = op.string_type(c, walk.options, long)?;
    let last = if string {
        let length = get(c, arg, "length")?;
        let one = c.number(1.0);
        let last = c.subtract_rooted(length, one)?;
        c.strict_equal_rooted(current, last)?
    } else {
        false
    };
    if !string || last {
        let flag = affix(c, "-", short, "")?;
        op.push(c, expanded, flag)?;
        return Ok(true);
    }
    let rest = op.slice(c, arg, offset, None)?;
    let flag = affix(c, "-", rest, "")?;
    op.push(c, expanded, flag)?;
    Ok(false)
}

/// Puts the expanded flags back in place of the group among the remaining arguments.
fn unshift_flags(c: &mut Context<'_>, walk: Walk, expanded: RootId) -> Result<(), RootedError> {
    let unshift = get(c, walk.op.0, "arrayUnshift")?;
    let receiver = c.undefined();
    walk.op.call(
        c,
        "reflectApply",
        receiver,
        &[unshift, walk.remaining, expanded],
    )?;
    Ok(())
}

fn lone_short(c: &mut Context<'_>, op: Operations, arg: RootId) -> Result<bool, RootedError> {
    let length = get(c, arg, "length")?;
    let two = c.number(SHORT_OPTION_LENGTH as f64);
    if !c.strict_equal_rooted(length, two)? {
        return Ok(false);
    }
    let first = op.char_at(c, arg, 0)?;
    if !text_is(c, first, "-")? {
        return Ok(false);
    }
    let second = op.char_at(c, arg, 1)?;
    Ok(!text_is(c, second, "-")?)
}

fn short_form(c: &mut Context<'_>, op: Operations, arg: RootId) -> Result<bool, RootedError> {
    if length_at_most(c, arg, SHORT_OPTION_LENGTH as f64)? {
        return Ok(false);
    }
    let first = op.char_at(c, arg, 0)?;
    if !text_is(c, first, "-")? {
        return Ok(false);
    }
    let second = op.char_at(c, arg, 1)?;
    Ok(!text_is(c, second, "-")?)
}

fn short_group(
    c: &mut Context<'_>,
    op: Operations,
    arg: RootId,
    options: RootId,
) -> Result<bool, RootedError> {
    if !short_form(c, op, arg)? {
        return Ok(false);
    }
    let short = op.char_at(c, arg, 1)?;
    let long = op.find_long(c, options, short)?;
    Ok(!op.string_type(c, options, long)?)
}

fn short_value(
    c: &mut Context<'_>,
    op: Operations,
    arg: RootId,
    options: RootId,
) -> Result<bool, RootedError> {
    validate_object(c, options, &"options".encode_utf16().collect::<Vec<_>>())?;
    if !short_form(c, op, arg)? {
        return Ok(false);
    }
    let short = op.char_at(c, arg, 1)?;
    let long = op.find_long(c, options, short)?;
    op.string_type(c, options, long)
}

fn long_form(
    c: &mut Context<'_>,
    op: Operations,
    arg: RootId,
    inline: bool,
) -> Result<bool, RootedError> {
    if !length_above(c, arg, LONG_PREFIX_LENGTH as f64)? || !op.starts(c, arg, "--")? {
        return Ok(false);
    }
    let equal = c.string_rooted("=");
    let offset = c.number((LONG_PREFIX_LENGTH + 1) as f64);
    let contains = op.call(c, "stringIncludes", arg, &[equal, offset])?;
    Ok(c.truthy_rooted(contains)? == inline)
}
