//! The value of an intrinsic method call: `Number.prototype` formats, `charCodeAt`, and an array's `push`, `pop` and `join`.
use super::homes::holder;
use super::math::{MOST_FORMAT_DIGITS, NUMBER_METHODS};
use super::*;

/// A method of `Number.prototype` formats its Number receiver at the digits its argument names, which a range
/// proves in the method's domain: a text an edge row writes.
pub(super) fn number_method_call(
    state: &[Val],
    instruction: WideInstruction,
    index: u8,
    arguments: &[Val],
) -> Result<Val, String> {
    let receiver = register(state, instruction.register_c())?;
    let least = NUMBER_METHODS
        .get(usize::from(index))
        .map_or(0, |(_, _, least)| *least);
    match (receiver, arguments.first()) {
        (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
        (receiver, Some(Val::Int(digits)))
            if receiver.rank().is_some()
                && digits.min >= least
                && digits.max <= MOST_FORMAT_DIGITS =>
        {
            Ok(Val::Bytes)
        }
        (receiver, digits) => Err(format!(
            "a Number method of {receiver:?} at digits {digits:?}"
        )),
    }
}

/// `text.charCodeAt(index)` of a text and an index the build holds: the code unit there, Static. A line's unit at an
/// index a comparison proved below its length (`stdin_lines::LINE_SITE`) is the line's unit count.
pub(super) fn char_code_call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    arguments: &[Val],
) -> Result<Val, String> {
    match (
        register(state, instruction.register_c())?,
        arguments.first(),
    ) {
        (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
        (Val::Text(text), _) => text_code_unit(&text, arguments),
        (Val::Line, Some(Val::Below(bound, _)))
            if *bound
                == (Bound {
                    site: stdin_lines::LINE_SITE,
                    holder: holder(cx, pc, instruction.register_c()),
                }) =>
        {
            Ok(Val::Int(stdin_lines::UNITS))
        }
        (receiver, _) => Err(format!("charCodeAt of {receiver:?}")),
    }
}

/// The code unit of `text` at the index its `charCodeAt` argument names (index 0 where none is passed).
fn text_code_unit(text: &str, arguments: &[Val]) -> Result<Val, String> {
    let index = match arguments.first() {
        None => Some(0),
        Some(Val::Int(range)) if range.min == range.max => usize::try_from(range.min).ok(),
        _ => None,
    };
    let unit = index
        .and_then(|index| text.encode_utf16().nth(index))
        .ok_or_else(|| format!("charCodeAt of {text:?} at {:?}", arguments.first()))?;
    Ok(Val::Int(IntRange::singleton(i32::from(unit))))
}

/// A push appends one value the array's words hold (a number or a pointer) to an array literal of no elements, and
/// answers its new length.
pub(super) fn push_call(
    cx: &Context<'_>,
    site: (u32, u32),
    arguments: &[Val],
    out: &mut Out,
) -> Result<Val, String> {
    let [value] = arguments else {
        return Err("a push of other than one value".into());
    };
    if cx.facts.element(site, 0).is_some() {
        return Err("a push to an array literal with elements".into());
    }
    // A string is pushed as its string value's word (`Val::Str`, `Emitter::push`).
    let value = match value {
        value if value.string() || value.held_bytes() => &Val::Str,
        value => value,
    };
    // A number that may be absent is pushed as the word that keeps `undefined` and `null` apart (`Emitter::pushed_word`).
    if !value.numeric_or_undefined() && !value.is_pointer() && *value != Val::Unset {
        return Err(format!("a push of {value:?}"));
    }
    out.facts.push(site, value);
    Ok(Val::Int(
        IntRange::bounds(1, IntRange::FULL.max).unwrap_or(IntRange::FULL),
    ))
}

/// A pop removes a growing array's last value, a pointer, and answers it, or `undefined` where none is left.
pub(super) fn pop_call(cx: &Context<'_>, site: (u32, u32), out: &mut Out) -> Result<Val, String> {
    if !out.facts.popped.contains(&site) {
        out.facts.popped.push(site);
    }
    match cx.facts.grown(site) {
        None => Ok(Val::Unset),
        Some(values) if values.is_pointer() && !values.string() => Ok(values.join(&Val::Undefined)),
        Some(values) => Err(format!("a pop of values of {values:?}")),
    }
}

/// A join of an array of strings with a Static separator (`,` where none is passed): one string.
pub(super) fn join_call(
    cx: &Context<'_>,
    site: (u32, u32),
    arguments: &[Val],
) -> Result<Val, String> {
    match arguments {
        [] | [Val::Text(_)] => {}
        other => return Err(format!("a join with {other:?}")),
    }
    match cx.facts.grown(site) {
        Some(Val::Str) => Ok(Val::Str),
        // No push joined yet this round (a later round's may): nothing so far.
        Some(Val::Unset) | None => Ok(Val::Unset),
        other => Err(format!("a join of an array of {other:?}")),
    }
}
