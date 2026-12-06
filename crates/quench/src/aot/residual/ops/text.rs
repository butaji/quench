//! Text units and characters: `charCodeAt` and `charAt` of a text the build holds.
use super::*;

/// `charCodeAt` of the Static `text` at an index of kind `index` (`None`: 0): the unit there, Static, at an index the
/// build holds; at an int32 index within the text, an int32 among its units; at any other int32 one, a Number (NaN
/// past either end).
pub(super) fn text_unit(text: &str, index: Option<&Val>) -> Result<Val, String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let range = match index {
        None => IntRange::singleton(0),
        Some(kind) if kind.rank() == Some(RANK_INT32) => kind.range().unwrap_or(IntRange::FULL),
        Some(kind) => return Err(format!("charCodeAt of {text:?} at {kind:?}")),
    };
    let within = usize::try_from(range.min)
        .ok()
        .zip(usize::try_from(range.max).ok())
        .filter(|(_, max)| *max < units.len());
    Ok(match within {
        Some((min, max)) => {
            let held = &units[min..=max];
            let (low, high) = (held.iter().min(), held.iter().max());
            low.zip(high)
                .and_then(|(low, high)| IntRange::bounds(i64::from(*low), i64::from(*high)))
                .map_or(Val::Number, Val::Int)
        }
        None => Val::Number,
    })
}

/// `charAt` of the Static `text` at an index of kind `index` (`None`: 0): the one-unit text there (`""` past either
/// end), Static, at an index the build holds; at any other int32 index of an ASCII text, a string value.
pub(super) fn text_char(text: &str, index: Option<&Val>) -> Result<Val, String> {
    let range = match index {
        None => IntRange::singleton(0),
        Some(kind) if kind.rank() == Some(RANK_INT32) => kind.range().unwrap_or(IntRange::FULL),
        Some(kind) => return Err(format!("charAt of {text:?} at {kind:?}")),
    };
    if range.min != range.max {
        return text
            .is_ascii()
            .then_some(Val::Str)
            .ok_or_else(|| format!("charAt of {text:?} at {range:?}"));
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    match usize::try_from(range.min).ok().and_then(|at| units.get(at)) {
        None => Ok(Val::Text("".into())),
        Some(unit) => String::from_utf16(&[*unit])
            .map(|unit| Val::Text(unit.as_str().into()))
            .map_err(|_| format!("charAt of {text:?} at a lone surrogate")),
    }
}
