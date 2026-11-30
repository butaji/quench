use super::tags::{MIN_VARIANT_LENGTH, is_script_subtag, locale_base_name};
use crate::intl_display_names::ALPHA2_LENGTH;

use super::tags::ALPHA3_LENGTH;
const LANGUAGE_PART: usize = 0;
const SCRIPT_PART: usize = 1;
const REGION_PART: usize = 2;
const VARIANT_PART: usize = 3;
const UNDETERMINED_LANGUAGE: &str = "und";
const DEFAULT_LIKELY_SUBTAGS: (&str, &str) = ("Latn", "US");
const DEFAULT_LIKELY_LANGUAGE: &str = "en";
const LIKELY_SUBTAGS: &[(&str, (&str, &str))] = &[
    ("aa", ("Latn", "ET")),
    ("aae", ("Latn", "IT")),
    ("ar", ("Arab", "EG")),
    ("bg", ("Cyrl", "BG")),
    ("cs", ("Latn", "CZ")),
    ("de", ("Latn", "DE")),
    ("en", ("Latn", "US")),
    ("es", ("Latn", "ES")),
    ("fr", ("Latn", "FR")),
    ("he", ("Hebr", "IL")),
    ("hak", ("Hans", "CN")),
    ("hsn", ("Hans", "CN")),
    ("hy", ("Armn", "AM")),
    ("hyw", ("Armn", "AM")),
    ("hi", ("Deva", "IN")),
    ("jbo", ("Latn", "001")),
    ("ja", ("Jpan", "JP")),
    ("ko", ("Kore", "KR")),
    ("ru", ("Cyrl", "RU")),
    ("ro", ("Latn", "RO")),
    ("sr", ("Cyrl", "RS")),
    ("th", ("Thai", "TH")),
    ("pap", ("Latn", "CW")),
    ("uz", ("Latn", "UZ")),
    ("zh", ("Hans", "CN")),
];

fn likely_subtags(language: &str) -> (&'static str, &'static str) {
    LIKELY_SUBTAGS
        .iter()
        .find(|(name, _)| *name == language)
        .map_or(DEFAULT_LIKELY_SUBTAGS, |&(_, subtags)| subtags)
}

/// Tags the algorithm leaves alone: the `xtg` alias and `posix`.
fn is_unmaximizable_tag(tag: &str) -> bool {
    tag == "xtg" || tag.starts_with("xtg-") || tag == "posix"
}

/// The region a script implies when the tag names none.
fn implied_region<'a>(language: &str, script: Option<&str>, likely: &'a str) -> &'a str {
    match (language, script) {
        ("en", Some("Shaw")) => "GB",
        ("zh", Some("Hant")) => "TW",
        _ => likely,
    }
}

fn inferred_language<'a>(language: &'a str, script: Option<&str>, region: Option<&str>) -> &'a str {
    if language != UNDETERMINED_LANGUAGE {
        return language;
    }
    match (script, region) {
        (Some("Thai"), _) => "th",
        (_, Some("AT")) => "de",
        (_, Some("CW")) => "pap",
        (_, Some("419")) => "es",
        (_, Some("150" | "AQ")) => "en",
        (Some("Cyrl"), Some("RO")) => "bg",
        _ => DEFAULT_LIKELY_LANGUAGE,
    }
}

pub(super) fn maximize_locale(tag: &str) -> String {
    if is_unmaximizable_tag(tag) {
        return tag.to_owned();
    }
    let base = locale_base_name(tag);
    let extension = &tag[base.len()..];
    let parts = base.split('-').collect::<Vec<_>>();
    let language = parts
        .get(LANGUAGE_PART)
        .copied()
        .unwrap_or(UNDETERMINED_LANGUAGE);
    let script = parts
        .iter()
        .skip(SCRIPT_PART)
        .find(|part| is_script_subtag(part))
        .copied();
    let region = parts
        .iter()
        .skip(SCRIPT_PART)
        .find(|part| part.len() == ALPHA2_LENGTH || part.len() == ALPHA3_LENGTH)
        .copied();
    let variants = parts
        .iter()
        .skip(SCRIPT_PART)
        .filter(|part| {
            part.len() >= MIN_VARIANT_LENGTH && Some(**part) != script && Some(**part) != region
        })
        .copied()
        .collect::<Vec<_>>();
    append_variants(
        maximized_subtags(language, script, region),
        &variants,
        extension,
    )
}

fn maximized_subtags(language: &str, script: Option<&str>, region: Option<&str>) -> String {
    let inferred = inferred_language(language, script, region);
    let (likely_script, likely_region) = likely_subtags(inferred);
    let default_script = if inferred == "zh" && matches!(region, Some("TW" | "HK" | "MO")) {
        "Hant"
    } else {
        likely_script
    };
    let default_region = implied_region(inferred, script, likely_region);
    format!(
        "{inferred}-{}-{}",
        script.unwrap_or(default_script),
        region.unwrap_or(default_region)
    )
}

fn append_variants(subtags: String, variants: &[&str], extension: &str) -> String {
    if variants.is_empty() {
        format!("{subtags}{extension}")
    } else {
        format!("{subtags}-{}{extension}", variants.join("-"))
    }
}

pub(super) fn minimize_locale(tag: &str) -> String {
    if is_unmaximizable_tag(tag) {
        return tag.to_owned();
    }
    let maximized = maximize_locale(tag);
    let base = locale_base_name(&maximized);
    let extension = &maximized[base.len()..];
    let parts = base.split('-').collect::<Vec<_>>();
    let language = parts
        .get(LANGUAGE_PART)
        .copied()
        .unwrap_or(UNDETERMINED_LANGUAGE);
    let script = parts.get(SCRIPT_PART).copied().unwrap_or("Latn");
    let region = parts.get(REGION_PART).copied().unwrap_or("US");
    let variants = parts.get(VARIANT_PART..).unwrap_or(&[]);
    let (likely_script, likely_region) = likely_subtags(language);
    let default_region = implied_region(language, Some(script), likely_region);
    let minimized = if language == "zh" && script == "Hant" && region == "TW" {
        "zh-TW".to_owned()
    } else if script == likely_script && region == default_region {
        language.to_owned()
    } else if script == likely_script {
        format!("{language}-{region}")
    } else if region == default_region {
        format!("{language}-{script}")
    } else {
        format!("{language}-{script}-{region}")
    };
    append_variants(minimized, variants, extension)
}
