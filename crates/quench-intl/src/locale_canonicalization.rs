use std::collections::HashSet;
use std::ops::RangeInclusive;

mod aliases;
mod extensions;
mod ordering;

pub use aliases::{canonical_region, language_alias, titlecase_script};
use aliases::{canonicalize_grandfathered, canonicalize_variant_aliases, deprecated_to_preferred};
use extensions::{
    canonicalize_unicode_aliases, validate_extension_boundaries, validate_transformed_extensions,
    validate_unicode_extension_keys,
};
use ordering::reorder_extensions;

/// A language tag that is not a structurally valid BCP-47 identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLanguageTag;

/// Subtag length facts of BCP-47 (RFC 5646), named once for every validator here.
const SINGLETON_LENGTH: usize = 1;
const KEY_LENGTH: usize = 2;
const REGION_ALPHA_LENGTH: usize = 2;
pub const REGION_DIGIT_LENGTH: usize = 3;
const SCRIPT_LENGTH: usize = 4;
const DIGIT_VARIANT_LENGTH: usize = 4;
pub const SHORT_LANGUAGE_LENGTHS: RangeInclusive<usize> = 2..=3;
/// The length of an extended language subtag, which follows a four-letter language.
const EXTLANG_LENGTH: usize = 3;
const REGISTERED_LENGTHS: RangeInclusive<usize> = 5..=8;
const VARIANT_LENGTHS: RangeInclusive<usize> = 4..=8;
const TRANSFORMED_VALUE_LENGTHS: RangeInclusive<usize> = 3..=8;

/// Canonicalize a single BCP-47 language tag.
pub fn canonicalize_locale_identifier(tag: &str) -> Result<String, InvalidLanguageTag> {
    if let Some(result) = legacy_tag(&tag.to_ascii_lowercase()) {
        return result;
    }
    if tag.is_empty()
        || tag.eq_ignore_ascii_case("nan")
        || !tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(InvalidLanguageTag);
    }
    let mut parts = tag.split('-');
    let language = parts.next().ok_or(InvalidLanguageTag)?;
    if !(SHORT_LANGUAGE_LENGTHS.contains(&language.len())
        || REGISTERED_LENGTHS.contains(&language.len()))
        || !language.chars().all(|c| c.is_ascii_alphabetic())
    {
        return Err(InvalidLanguageTag);
    }
    let parts: Vec<&str> = parts.collect();
    let (mut out, script_done) = language_prefix(language, &parts);
    let (parts, replacement) = apply_armenian_variant_alias(&out, &parts);
    if let Some(value) = replacement {
        out[0] = value;
    }
    let parts = parts.to_vec();
    validate_transformed_extensions(&parts)?;
    Ok(canonicalize_subtags(parts, out, script_done)?.join("-"))
}

/// Tags with a fixed canonical form, or that are never valid, keyed by lowercased tag.
fn legacy_tag(tag: &str) -> Option<Result<String, InvalidLanguageTag>> {
    let canonical = match tag {
        "art-lojban" => "jbo",
        "cel-gaulish" => "xtg",
        "zh-guoyu" => "zh",
        "zh-hakka" => "hak",
        "zh-xiang" => "hsn",
        "en-gb-oed" | "zh-min" | "i-default" => return Some(Err(InvalidLanguageTag)),
        _ => return None,
    };
    Some(Ok(canonical.to_string()))
}

/// The canonical language subtags a tag starts with, and whether a script was already supplied.
fn language_prefix(language: &str, parts: &[&str]) -> (Vec<String>, bool) {
    if language.eq_ignore_ascii_case("sh") {
        let script_given = parts.first().is_some_and(|part| is_script_shape(part));
        return if script_given {
            (vec!["sr".to_string()], false)
        } else {
            (vec!["sr".to_string(), "Latn".to_string()], true)
        };
    }
    if language.eq_ignore_ascii_case("cnr") {
        let region_given = parts.first().is_some_and(|part| is_region_shape(part));
        let mut out = vec!["sr".to_string()];
        if !region_given {
            out.push("ME".to_string());
        }
        return (out, false);
    }
    (vec![language_alias(language.to_ascii_lowercase())], false)
}

fn apply_armenian_variant_alias<'a>(
    out: &[String],
    parts: &'a [&'a str],
) -> (&'a [&'a str], Option<String>) {
    if out.first().map(String::as_str) != Some("hy") {
        return (parts, None);
    }
    match parts.first().copied() {
        Some("arevela") => (&parts[1..], None),
        Some("arevmda") => (&parts[1..], Some("hyw".to_string())),
        _ => (parts, None),
    }
}

fn canonicalize_subtags(
    parts: Vec<&str>,
    out: Vec<String>,
    script_done: bool,
) -> Result<Vec<String>, InvalidLanguageTag> {
    validate_unicode_extension_keys(&parts)?;
    let aliased = canonicalize_unicode_aliases(&parts);
    let variant_aliased = canonicalize_variant_aliases(&aliased);
    let parts: Vec<&str> = variant_aliased.iter().map(String::as_str).collect();
    validate_extension_boundaries(&parts)?;
    let mut builder = TagBuilder::new(out, script_done);
    for (index, part) in parts.into_iter().enumerate() {
        builder.accept(index, part)?;
    }
    let canonical = canonicalize_grandfathered(deprecated_to_preferred(builder.out));
    Ok(reorder_extensions(canonical))
}

/// The output tag and the state the BCP-47 subtag grammar needs while it is built.
struct TagBuilder {
    out: Vec<String>,
    script_done: bool,
    region_done: bool,
    extension: bool,
    variants: HashSet<String>,
    four_letter_language: bool,
}

impl TagBuilder {
    fn new(out: Vec<String>, script_done: bool) -> Self {
        let four_letter_language = out
            .first()
            .is_some_and(|language| language.len() == SCRIPT_LENGTH);
        Self {
            out,
            script_done,
            region_done: false,
            extension: false,
            variants: HashSet::new(),
            four_letter_language,
        }
    }

    fn accept(&mut self, index: usize, part: &str) -> Result<(), InvalidLanguageTag> {
        if part.is_empty()
            || index == 0 && self.four_letter_language && is_alpha_of_length(part, EXTLANG_LENGTH)
        {
            return Err(InvalidLanguageTag);
        }
        if self.extension || part.len() == SINGLETON_LENGTH {
            self.push_extension(part);
            return Ok(());
        }
        if self.region_done && is_region_shape(part) || !self.variant_is_new(part) {
            return Err(InvalidLanguageTag);
        }
        self.push_classified(part)
    }

    fn push_extension(&mut self, part: &str) {
        self.out.push(part.to_ascii_lowercase());
        self.extension = true;
    }

    fn variant_is_new(&mut self, part: &str) -> bool {
        !is_variant_shape(part) || self.variants.insert(part.to_ascii_lowercase())
    }

    fn push_classified(&mut self, part: &str) -> Result<(), InvalidLanguageTag> {
        match classify_subtag(part, self.script_done, self.region_done) {
            Subtag::Script => {
                self.out.push(titlecase_script(part));
                self.script_done = true;
            }
            Subtag::Region => {
                let region = canonical_region(part, &self.out);
                self.out.push(region);
                self.region_done = true;
            }
            Subtag::Variant => self.out.push(part.to_ascii_lowercase()),
            Subtag::Extension => return Err(InvalidLanguageTag),
        }
        Ok(())
    }
}

enum Subtag {
    Script,
    Region,
    Variant,
    Extension,
}

fn classify_subtag(part: &str, script_done: bool, region_done: bool) -> Subtag {
    if is_script_shape(part) {
        if region_done {
            return Subtag::Extension;
        }
        if !script_done {
            return Subtag::Script;
        }
    }
    if !region_done && is_region_shape(part) {
        Subtag::Region
    } else if is_variant_shape(part) {
        Subtag::Variant
    } else {
        Subtag::Extension
    }
}

fn is_alpha_of_length(part: &str, length: usize) -> bool {
    part.len() == length && part.chars().all(|c| c.is_ascii_alphabetic())
}

fn is_script_shape(part: &str) -> bool {
    is_alpha_of_length(part, SCRIPT_LENGTH)
}

/// Whether `part` has a region's shape: two ASCII letters, or three ASCII digits.
pub fn is_region_shape(part: &str) -> bool {
    is_alpha_of_length(part, REGION_ALPHA_LENGTH)
        || (part.len() == REGION_DIGIT_LENGTH && part.chars().all(|c| c.is_ascii_digit()))
}

fn is_variant_shape(part: &str) -> bool {
    let alphanumeric = part.chars().all(|c| c.is_ascii_alphanumeric());
    let first = part.chars().next();
    let alpha_variant = is_script_shape(part)
        || (REGISTERED_LENGTHS.contains(&part.len())
            && first.is_some_and(|character| character.is_ascii_alphabetic()));
    let numeric_variant = first.is_some_and(|character| character.is_ascii_digit());
    VARIANT_LENGTHS.contains(&part.len()) && alphanumeric && (alpha_variant || numeric_variant)
}

fn is_transformed_language(part: &str) -> bool {
    (SHORT_LANGUAGE_LENGTHS.contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphabetic()))
        || (REGISTERED_LENGTHS.contains(&part.len())
            && part.chars().all(|c| c.is_ascii_alphanumeric()))
}
