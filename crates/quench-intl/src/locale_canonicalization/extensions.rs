use super::*;

pub(super) fn validate_transformed_extensions(parts: &[&str]) -> Result<(), InvalidLanguageTag> {
    for (index, part) in parts.iter().enumerate() {
        if part.eq_ignore_ascii_case("x") {
            break;
        }
        if part.eq_ignore_ascii_case("t") {
            let end = parts[index + 1..]
                .iter()
                .position(|part| part.len() == SINGLETON_LENGTH)
                .map_or(parts.len(), |offset| index + 1 + offset);
            if end < parts.len() && end + 1 == parts.len() {
                return Err(InvalidLanguageTag);
            }
            validate_transformed_fields(&parts[index + 1..end])?;
        }
    }
    Ok(())
}

fn validate_transformed_fields(parts: &[&str]) -> Result<(), InvalidLanguageTag> {
    if parts.is_empty() {
        return Err(InvalidLanguageTag);
    }
    let mut index = if is_transformed_language(parts[0]) {
        transformed_language_length(parts)
    } else {
        0
    };
    validate_transformed_variants(&parts[..index])?;
    while index < parts.len() {
        index = validate_transformed_field(parts, index)?;
    }
    Ok(())
}

/// Checks the `key value…` field at `index` and returns the index just past it.
fn validate_transformed_field(parts: &[&str], index: usize) -> Result<usize, InvalidLanguageTag> {
    let key = parts[index];
    if key.len() != KEY_LENGTH || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(InvalidLanguageTag);
    }
    let start = index + 1;
    let mut end = start;
    while end < parts.len() && parts[end].len() != KEY_LENGTH {
        if !TRANSFORMED_VALUE_LENGTHS.contains(&parts[end].len())
            || !parts[end].chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(InvalidLanguageTag);
        }
        end += 1;
    }
    if start == end {
        return Err(InvalidLanguageTag);
    }
    Ok(end)
}

fn validate_transformed_variants(parts: &[&str]) -> Result<(), InvalidLanguageTag> {
    let mut seen = std::collections::HashSet::new();
    for part in parts {
        let variant = REGISTERED_LENGTHS.contains(&part.len())
            || (part.len() == DIGIT_VARIANT_LENGTH && part.as_bytes()[0].is_ascii_digit());
        if variant && !seen.insert(part.to_ascii_lowercase()) {
            return Err(InvalidLanguageTag);
        }
    }
    Ok(())
}

/// Length of the transformed language, its script, region and variants, as a prefix of `parts`.
fn transformed_language_length(parts: &[&str]) -> usize {
    let mut index = 1;
    if parts.get(index).is_some_and(|part| is_script_shape(part)) {
        index += 1;
    }
    if parts.get(index).is_some_and(|part| is_region_shape(part)) {
        index += 1;
    }
    while parts
        .get(index)
        .is_some_and(|part| is_transformed_variant(part))
    {
        index += 1;
    }
    index
}

fn is_transformed_variant(part: &str) -> bool {
    (REGISTERED_LENGTHS.contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric()))
        || (part.len() == DIGIT_VARIANT_LENGTH
            && part.chars().next().is_some_and(|c| c.is_ascii_digit())
            && part.chars().skip(1).all(|c| c.is_ascii_alphanumeric()))
}

pub(super) fn validate_unicode_extension_keys(parts: &[&str]) -> Result<(), InvalidLanguageTag> {
    for (index, part) in parts.iter().enumerate() {
        if !part.eq_ignore_ascii_case("u") {
            continue;
        }
        for value in &parts[index + 1..] {
            if value.len() == SINGLETON_LENGTH {
                break;
            }
            if value.len() == KEY_LENGTH
                && !value
                    .chars()
                    .nth(1)
                    .is_some_and(|character| character.is_ascii_alphabetic())
            {
                return Err(InvalidLanguageTag);
            }
        }
    }
    Ok(())
}

pub(super) fn canonicalize_unicode_aliases(parts: &[&str]) -> Vec<String> {
    let mut result = Vec::new();
    let mut index = 0;
    while index < parts.len() {
        result.push(parts[index].to_ascii_lowercase());
        if parts[index].eq_ignore_ascii_case("u") {
            index += 1;
            append_unicode_extension(parts, &mut index, &mut result);
        } else {
            index += 1;
        }
    }
    result
}

fn append_unicode_extension(parts: &[&str], index: &mut usize, result: &mut Vec<String>) {
    while *index < parts.len() && parts[*index].len() != SINGLETON_LENGTH {
        let key = parts[*index].to_ascii_lowercase();
        result.push(key.clone());
        *index += 1;
        if key.len() != KEY_LENGTH {
            continue;
        }
        let start = *index;
        while *index < parts.len()
            && parts[*index].len() != KEY_LENGTH
            && parts[*index].len() != SINGLETON_LENGTH
        {
            *index += 1;
        }
        let values = &parts[start..*index];
        if is_true_alias(&key, values) {
            continue;
        }
        if let Some(alias) = unicode_alias(&key, values) {
            result.push(alias.to_string());
        } else {
            result.extend(values.iter().map(|value| value.to_ascii_lowercase()));
        }
    }
}

fn is_true_alias(key: &str, values: &[&str]) -> bool {
    matches!(key, "kb" | "kc" | "kh" | "kk" | "kn") && values == ["yes"]
}

/// Unicode extension keys and values with a canonical replacement: key, values, alias.
const UNICODE_ALIASES: &[(&str, &[&str], &str)] = &[
    ("ca", &["ethiopic", "amete", "alem"], "ethioaa"),
    ("ca", &["islamicc"], "islamic-civil"),
    ("ks", &["primary"], "level1"),
    ("ks", &["secondary"], "level2"),
    ("ks", &["tertiary"], "level3"),
    ("ks", &["quaternary"], "level4"),
    ("ks", &["quarternary"], "level4"),
    ("ks", &["identical"], "identic"),
    ("ms", &["imperial"], "uksystem"),
    ("rg", &["no23"], "no50"),
    ("sd", &["no23"], "no50"),
    ("rg", &["cn11"], "cnbj"),
    ("sd", &["cn11"], "cnbj"),
    ("rg", &["cz10a"], "cz110"),
    ("sd", &["cz10a"], "cz110"),
    ("rg", &["fra"], "frges"),
    ("sd", &["fra"], "frges"),
    ("rg", &["frg"], "frges"),
    ("sd", &["frg"], "frges"),
    ("rg", &["lud"], "lucl"),
    ("sd", &["lud"], "lucl"),
    ("tz", &["cnckg"], "cnsha"),
    ("tz", &["eire"], "iedub"),
    ("tz", &["est"], "papty"),
    ("tz", &["gmt0"], "gmt"),
    ("tz", &["uct"], "utc"),
    ("tz", &["zulu"], "utc"),
];

fn unicode_alias(key: &str, values: &[&str]) -> Option<&'static str> {
    UNICODE_ALIASES
        .iter()
        .find_map(|&(alias_key, alias_values, alias)| {
            (alias_key == key && alias_values == values).then_some(alias)
        })
}

pub(super) fn validate_extension_boundaries(parts: &[&str]) -> Result<(), InvalidLanguageTag> {
    let mut index = 0;
    let mut seen: Vec<&str> = Vec::new();
    while index < parts.len() {
        if parts[index].len() != SINGLETON_LENGTH {
            index += 1;
            continue;
        }
        if parts[index].eq_ignore_ascii_case("x") {
            if index + 1 == parts.len() {
                return Err(InvalidLanguageTag);
            }
            return Ok(());
        }
        if seen
            .iter()
            .any(|key| key.eq_ignore_ascii_case(parts[index]))
        {
            return Err(InvalidLanguageTag);
        }
        seen.push(parts[index]);
        index += 1;
        if index == parts.len() || parts[index].len() == SINGLETON_LENGTH {
            return Err(InvalidLanguageTag);
        }
        while index < parts.len() && parts[index].len() != SINGLETON_LENGTH {
            index += 1;
        }
    }
    Ok(())
}
