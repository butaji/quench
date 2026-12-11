//! Properties of strings: the emoji sequences, keycaps and flags a `\p{...}` class of strings matches.
use super::*;

pub(super) fn is_string_property(name: &str) -> bool {
    matches!(
        name,
        "Basic_Emoji"
            | "RGI_Emoji"
            | "RGI_Emoji_Flag_Sequence"
            | "RGI_Emoji_Modifier_Sequence"
            | "RGI_Emoji_Tag_Sequence"
            | "RGI_Emoji_ZWJ_Sequence"
    )
}

/// The most units a property of strings matches (`RGI_Emoji` and `RGI_Emoji_ZWJ_Sequence`).
pub(super) const STRING_PROPERTY_MAX_UNITS: usize = 16;

/// The most units a basic emoji matches: a code point, or one and U+FE0F.
const BASIC_EMOJI_MAX_UNITS: usize = 2;
/// The most units a flag or modifier sequence matches: a base, U+FE0F and a modifier.
const SEQUENCE_MAX_UNITS: usize = 3;
/// The most units a tag sequence matches: its black flag, the tags of a region and the cancel tag.
const TAG_SEQUENCE_MAX_UNITS: usize = 8;
/// The units of a flag: two regional indicators.
const FLAG_UNITS: usize = 2;
/// The fewest units of a tag sequence: its black flag, one tag and the cancel tag.
const MIN_TAG_UNITS: usize = 3;
/// The regional indicator code points, whose pairs spell a flag's region.
const REGIONAL_INDICATORS: (u32, u32) = ('\u{1F1E6}' as u32, '\u{1F1FF}' as u32);
/// The skin tone modifiers, which follow the base of a modifier sequence.
const SKIN_TONE_MODIFIERS: (u32, u32) = ('\u{1F3FB}' as u32, '\u{1F3FF}' as u32);
/// The tag characters of a tag sequence.
const TAG_CHARACTERS: (u32, u32) = ('\u{E0020}' as u32, '\u{E007E}' as u32);
/// The black flag, which starts a tag sequence.
const BLACK_FLAG: u32 = '\u{1F3F4}' as u32;
/// The cancel tag, which ends a tag sequence.
const CANCEL_TAG: u32 = '\u{E007F}' as u32;
/// The variation selector that asks for the emoji presentation of the unit before it.
const EMOJI_VARIATION_SELECTOR: u32 = '\u{FE0F}' as u32;
/// The zero width joiner, which joins the emoji of a ZWJ sequence.
const ZERO_WIDTH_JOINER: u32 = '\u{200D}' as u32;

/// The units of an `Emoji_Keycap_Sequence`: a key, U+FE0F, U+20E3.
pub(super) const KEYCAP_SEQUENCE_UNITS: usize = 3;

pub(super) fn string_property_widths(name: &str, input: &[Unit], position: usize) -> Vec<usize> {
    let mut widths = Vec::new();
    let limit = match name {
        "Basic_Emoji" => BASIC_EMOJI_MAX_UNITS,
        "RGI_Emoji_Flag_Sequence" | "RGI_Emoji_Modifier_Sequence" => SEQUENCE_MAX_UNITS,
        "RGI_Emoji_Tag_Sequence" => TAG_SEQUENCE_MAX_UNITS,
        _ => STRING_PROPERTY_MAX_UNITS,
    };
    for width in 1..=input.len().saturating_sub(position).min(limit) {
        if string_property_matches_units(name, &input[position..position + width]) {
            widths.push(width);
        }
    }
    widths
}

pub(super) fn string_property_matches_units(name: &str, units: &[Unit]) -> bool {
    match name {
        "Basic_Emoji" => is_basic_emoji_units(units),
        "RGI_Emoji_Flag_Sequence" => is_flag_units(units),
        "RGI_Emoji_Modifier_Sequence" => is_modifier_units(units),
        "RGI_Emoji_Tag_Sequence" => is_tag_units(units),
        "RGI_Emoji_ZWJ_Sequence" => is_zwj_units(units),
        "RGI_Emoji" => is_rgi_emoji_units(units),
        _ => false,
    }
}

/// Whether `units` are one RGI emoji of any kind: each kind `RGI_Emoji` names.
fn is_rgi_emoji_units(units: &[Unit]) -> bool {
    let kinds: [fn(&[Unit]) -> bool; 6] = [
        is_basic_emoji_units,
        is_keycap_units,
        is_flag_units,
        is_modifier_units,
        is_tag_units,
        is_zwj_units,
    ];
    kinds.iter().any(|is_kind| is_kind(units))
}

pub(super) fn is_keycap_units(units: &[Unit]) -> bool {
    matches!(
        units,
        [a, b, c] if (a.value == 35 || a.value == 42 || (0x30..=0x39).contains(&a.value))
            && b.value == 0xFE0F && c.value == 0x20E3
    )
}

pub(super) fn is_flag_units(units: &[Unit]) -> bool {
    units.len() == FLAG_UNITS
        && units
            .iter()
            .all(|unit| in_units(unit.value, &[REGIONAL_INDICATORS]))
}

pub(super) fn is_modifier_units(units: &[Unit]) -> bool {
    if !units
        .last()
        .is_some_and(|unit| in_units(unit.value, &[SKIN_TONE_MODIFIERS]))
    {
        return false;
    }
    let mut base = &units[..units.len().saturating_sub(1)];
    if base
        .last()
        .is_some_and(|unit| unit.value == EMOJI_VARIATION_SELECTOR)
    {
        base = &base[..base.len() - 1];
    }
    base.len() == 1 && is_basic_emoji_code_point(base[0].value)
}

pub(super) fn is_tag_units(units: &[Unit]) -> bool {
    units.len() >= MIN_TAG_UNITS
        && units.first().is_some_and(|unit| unit.value == BLACK_FLAG)
        && units.last().is_some_and(|unit| unit.value == CANCEL_TAG)
        && units[1..units.len() - 1]
            .iter()
            .all(|unit| in_units(unit.value, &[TAG_CHARACTERS]))
}

/// Whether `units` (code points) are one RGI emoji ZWJ sequence: a lookup in Unicode's list
/// (`emoji_zwj`), not any ZWJ-joined run of emoji, which would admit sequences Unicode never
/// recommended.
pub(super) fn is_zwj_units(units: &[Unit]) -> bool {
    units.iter().any(|unit| unit.value == ZERO_WIDTH_JOINER)
        && emoji_zwj::is_rgi_zwj_sequence(units.iter().map(|unit| unit.value))
}

pub(super) fn is_basic_emoji_units(units: &[Unit]) -> bool {
    match units {
        [unit] => is_basic_emoji_code_point(unit.value),
        [base, variation] => {
            variation.value == EMOJI_VARIATION_SELECTOR && is_basic_emoji_code_point(base.value)
        }
        _ => false,
    }
}

pub(super) fn is_basic_emoji_code_point(value: u32) -> bool {
    property_matches("Emoji", None, value)
}
