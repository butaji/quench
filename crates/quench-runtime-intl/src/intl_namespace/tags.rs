use super::*;
use crate::intl_display_names::{
    ALPHA2_LENGTH, LONG_SUBTAG_LENGTHS, REGION_DIGIT_LENGTH, SCRIPT_CODE_LENGTH,
    SHORT_LANGUAGE_LENGTHS, VARIANT_DIGIT_LENGTH,
};
use std::collections::BTreeMap;
use std::ops::RangeInclusive;

pub(super) const ALPHA3_LENGTH: usize = 3;
const TYPE_SUBTAG_LENGTHS: RangeInclusive<usize> = 3..=8;
pub(super) const MIN_VARIANT_LENGTH: usize = 4;
const EXTENSION_KEY_LENGTH: usize = 2;
const LANGUAGE_AND_SCRIPT_PARTS: usize = 2;
const LANGUAGE_ONLY_PARTS: usize = 1;
const ADJACENT_PAIR_LENGTH: usize = 2;
const FIRST_DAY_NUMBERS: &[(&str, &str)] = &[
    ("0", "sun"),
    ("7", "sun"),
    ("1", "mon"),
    ("2", "tue"),
    ("3", "wed"),
    ("4", "thu"),
    ("5", "fri"),
    ("6", "sat"),
];

pub(super) fn canonical_locale(locale: &str) -> Option<String> {
    let canonical =
        quench_intl::canonicalize_locale_identifier(&unique_unicode_keywords(locale)).ok()?;
    let canonical = if canonical == "cel-gaulish" {
        "xtg".to_owned()
    } else {
        canonical
    };
    Some(
        canonical
            .replace("-kn-true", "-kn")
            .replace("-kf-true", "-kf"),
    )
}

/// The subtags of a tag's `-u-` extension, split for rewriting: attributes, then keywords
/// with their values, then whatever extensions follow.
#[derive(Default)]
struct UnicodeExtension {
    attributes: Vec<String>,
    keywords: BTreeMap<String, Vec<String>>,
    trailing: String,
}

impl UnicodeExtension {
    /// Parses the text after `-u-`. A repeated keyword keeps its first value.
    fn parse(extension: &str) -> Self {
        let parts: Vec<&str> = extension.split('-').collect();
        let boundary = parts
            .iter()
            .position(|part| part.len() == 1)
            .unwrap_or(parts.len());
        let (unicode, trailing) = parts.split_at(boundary);
        let mut parsed = Self {
            trailing: trailing_suffix(trailing),
            ..Self::default()
        };
        let attribute_count = unicode
            .iter()
            .position(|part| part.len() == EXTENSION_KEY_LENGTH)
            .unwrap_or(unicode.len());
        parsed.attributes = unicode[..attribute_count]
            .iter()
            .map(|part| (*part).to_owned())
            .collect();
        let mut rest = &unicode[attribute_count..];
        while let Some((key, after_key)) = rest.split_first() {
            let value_count = after_key
                .iter()
                .position(|part| part.len() == EXTENSION_KEY_LENGTH)
                .unwrap_or(after_key.len());
            parsed.keywords.entry((*key).to_owned()).or_insert_with(|| {
                after_key[..value_count]
                    .iter()
                    .map(|part| (*part).to_owned())
                    .collect()
            });
            rest = &after_key[value_count..];
        }
        parsed
    }

    fn is_empty(&self) -> bool {
        self.attributes.is_empty() && self.keywords.is_empty()
    }

    /// Rebuilds the tag under `base`; attributes come out sorted.
    fn render(&self, base: &str) -> String {
        if self.is_empty() {
            return format!("{base}{}", self.trailing);
        }
        let mut subtags = self.attributes.clone();
        subtags.sort_unstable();
        for (key, values) in &self.keywords {
            subtags.push(key.clone());
            subtags.extend(values.iter().cloned());
        }
        format!("{base}-u-{}{}", subtags.join("-"), self.trailing)
    }
}

fn trailing_suffix(trailing: &[&str]) -> String {
    if trailing.is_empty() {
        String::new()
    } else {
        format!("-{}", trailing.join("-"))
    }
}

fn unique_unicode_keywords(locale: &str) -> String {
    let Some((base, extension)) = locale.split_once("-u-") else {
        return locale.to_owned();
    };
    let extension = UnicodeExtension::parse(extension);
    if extension.is_empty() {
        locale.to_owned()
    } else {
        extension.render(base)
    }
}

pub(super) fn set_unicode_keyword(locale: &str, key: &str, value: Option<&str>) -> String {
    let (base, mut extension) = match locale.split_once("-u-") {
        Some((base, extension)) => (base, UnicodeExtension::parse(extension)),
        None => (locale, UnicodeExtension::default()),
    };
    match value {
        Some(value) => {
            let values = if value == "true" {
                Vec::new()
            } else {
                value.split('-').map(str::to_owned).collect()
            };
            extension.keywords.insert(key.to_owned(), values);
        }
        None => {
            extension.keywords.remove(key);
        }
    }
    extension.render(base)
}

pub(super) fn locale_base_name(locale: &str) -> String {
    locale
        .split('-')
        .take_while(|part| part.len() != 1)
        .collect::<Vec<_>>()
        .join("-")
}

pub(super) fn unicode_locale_keyword(locale: &str, key: &str) -> Option<String> {
    let extension = locale.split_once("-u-")?.1;
    let parts = extension.split('-').collect::<Vec<_>>();
    let index = parts.iter().position(|part| *part == key)?;
    let end = parts
        .iter()
        .enumerate()
        .skip(index + 1)
        .find(|(_, part)| part.len() == EXTENSION_KEY_LENGTH || part.len() == 1)
        .map_or(parts.len(), |(end, _)| end);
    let value = parts[index + 1..end].join("-");
    Some(if value.is_empty() {
        "true".into()
    } else {
        value
    })
}

pub(super) fn is_script_subtag(part: &str) -> bool {
    part.len() == SCRIPT_CODE_LENGTH && part.bytes().all(|byte| byte.is_ascii_alphabetic())
}

/// A region as a tag lookup sees it: two letters, or three digits.
pub(super) fn is_region_part(part: &str) -> bool {
    part.len() == ALPHA2_LENGTH
        || (part.len() == REGION_DIGIT_LENGTH && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// A region as a user may set it, which is stricter than `is_region_part` on letters.
fn is_region_code(text: &str) -> bool {
    (text.len() == ALPHA2_LENGTH && text.bytes().all(|byte| byte.is_ascii_alphabetic()))
        || (text.len() == REGION_DIGIT_LENGTH && text.bytes().all(|byte| byte.is_ascii_digit()))
}

pub(super) fn is_variant_subtag(part: &str) -> bool {
    (LONG_SUBTAG_LENGTHS.contains(&part.len())
        && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        || (part.len() == VARIANT_DIGIT_LENGTH
            && part.as_bytes().first().is_some_and(u8::is_ascii_digit))
}

fn valid_language(value: &str) -> bool {
    (SHORT_LANGUAGE_LENGTHS.contains(&value.len()) || LONG_SUBTAG_LENGTHS.contains(&value.len()))
        && value.bytes().all(|byte| byte.is_ascii_alphabetic())
}

pub(super) fn option_value(
    p: &ResidualProgram,
    vm: &mut Vm,
    name: &str,
    value: &str,
) -> Result<String, JsError> {
    let well_formed = value.split('-').all(|part| {
        TYPE_SUBTAG_LENGTHS.contains(&part.len())
            && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
    });
    if well_formed {
        Ok(value.to_ascii_lowercase())
    } else {
        Err(vm.range_error(p, format!("invalid {name}")))
    }
}

pub(super) fn normalize_first_day_option(
    p: &ResidualProgram,
    vm: &mut Vm,
    value: &str,
) -> Result<String, JsError> {
    let value = value.to_ascii_lowercase();
    let weekday = FIRST_DAY_NUMBERS
        .iter()
        .find(|(number, _)| *number == value)
        .map_or(value.as_str(), |&(_, weekday)| weekday);
    if weekday == "true" {
        return Ok(weekday.into());
    }
    option_value(p, vm, "firstDayOfWeek", weekday)
}

pub(super) fn apply_locale_base_option(
    p: &ResidualProgram,
    vm: &mut Vm,
    locale: &str,
    option: &str,
    input: Value,
) -> Result<String, JsError> {
    let text = vm.to_string(p, input)?;
    let base = locale_base_name(locale);
    let suffix = &locale[base.len()..];
    let mut parts = base.split('-').map(str::to_owned).collect::<Vec<_>>();
    match option {
        "language" => set_language(p, vm, &mut parts, &text)?,
        "script" => set_script(p, vm, &mut parts, &text)?,
        "region" => set_region(p, vm, &mut parts, &text)?,
        "variants" => set_variants(p, vm, &mut parts, &text)?,
        _ => unreachable!(),
    }
    Ok(format!("{}{suffix}", parts.join("-")))
}

fn set_language(
    p: &ResidualProgram,
    vm: &mut Vm,
    parts: &mut [String],
    text: &str,
) -> Result<(), JsError> {
    if text.contains('-') || !valid_language(text) {
        return Err(vm.range_error(p, "invalid language".into()));
    }
    parts[0] = quench_intl::language_alias(text.to_ascii_lowercase());
    Ok(())
}

fn set_script(
    p: &ResidualProgram,
    vm: &mut Vm,
    parts: &mut Vec<String>,
    text: &str,
) -> Result<(), JsError> {
    if !is_script_subtag(text) {
        return Err(vm.range_error(p, "invalid script".into()));
    }
    let script = quench_intl::titlecase_script(text);
    if parts.get(1).is_some_and(|part| is_script_subtag(part)) {
        parts[1] = script;
    } else {
        parts.insert(1, script);
    }
    Ok(())
}

fn set_region(
    p: &ResidualProgram,
    vm: &mut Vm,
    parts: &mut Vec<String>,
    text: &str,
) -> Result<(), JsError> {
    if !is_region_code(text) {
        return Err(vm.range_error(p, "invalid region".into()));
    }
    let language = parts.first().cloned().unwrap_or_default();
    let region = quench_intl::canonical_region(text, &[language]);
    match (1..parts.len()).find(|&index| is_region_part(&parts[index])) {
        Some(index) => parts[index] = region,
        None => parts.push(region),
    }
    Ok(())
}

fn set_variants(
    p: &ResidualProgram,
    vm: &mut Vm,
    parts: &mut Vec<String>,
    text: &str,
) -> Result<(), JsError> {
    let mut variants = text
        .split('-')
        .map(|part| part.to_ascii_lowercase())
        .collect::<Vec<_>>();
    let invalid = variants.iter().any(|variant| !is_variant_subtag(variant));
    variants.sort();
    if invalid
        || variants
            .windows(ADJACENT_PAIR_LENGTH)
            .any(|pair| pair[0] == pair[1])
    {
        return Err(vm.range_error(p, "invalid variants".into()));
    }
    let region_index = (1..parts.len()).find(|&index| is_region_part(&parts[index]));
    let has_script = parts.get(1).is_some_and(|part| is_script_subtag(part));
    let variant_start = region_index.map_or(
        if has_script {
            LANGUAGE_AND_SCRIPT_PARTS
        } else {
            LANGUAGE_ONLY_PARTS
        },
        |index| index + 1,
    );
    parts.truncate(variant_start);
    parts.extend(variants);
    Ok(())
}
