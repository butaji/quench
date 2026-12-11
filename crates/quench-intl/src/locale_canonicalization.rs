/// A language tag that is not a structurally valid BCP-47 identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLanguageTag;

/// Canonicalize a single BCP-47 language tag.  // AUDIT(TOD-2545 #11) open work order (do it, then delete this comment; never delete it unfixed): name the subtag length bounds (2, 3, 4, 5..=8) as one const table in this file and reference them from every validator.
pub fn canonicalize_locale_identifier(tag: &str) -> Result<String, InvalidLanguageTag> {
    match tag.to_ascii_lowercase().as_str() {
        "art-lojban" => return Ok("jbo".to_string()),
        "cel-gaulish" => return Ok("xtg".to_string()),
        "zh-guoyu" => return Ok("zh".to_string()),
        "zh-hakka" => return Ok("hak".to_string()),
        "zh-xiang" => return Ok("hsn".to_string()),
        "en-gb-oed" | "zh-min" | "i-default" => {
            return Err(InvalidLanguageTag);
        }
        _ => {}
    }
    if tag.is_empty()
        || tag.eq_ignore_ascii_case("nan")
        || !tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(InvalidLanguageTag);
    }
    let mut parts = tag.split('-');
    let language = parts.next().ok_or(InvalidLanguageTag)?;
    if !matches!(language.len(), 2 | 3 | 5..=8)
        || language.is_empty()
        || !language.chars().all(|c| c.is_ascii_alphabetic())
    {
        return Err(InvalidLanguageTag);
    }
    let parts: Vec<&str> = parts.collect();
    let mut out = Vec::new();
    let mut script_done = false;
    if language.eq_ignore_ascii_case("sh") {
        out.push("sr".to_string());
        if !parts.first().is_some_and(|part| {
            part.len() == 4
                && part
                    .chars()
                    .all(|character| character.is_ascii_alphabetic())
        }) {
            out.push("Latn".to_string());
            script_done = true;
        }
    } else if language.eq_ignore_ascii_case("cnr") {
        out.push("sr".to_string());
        if !parts.first().is_some_and(|part| {
            (part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
                || (part.len() == 3 && part.chars().all(|c| c.is_ascii_digit()))
        }) {
            out.push("ME".to_string());
        }
    } else {
        out.push(language_alias(language.to_ascii_lowercase()));
    }
    let (parts, replacement) = apply_armenian_variant_alias(&out, &parts);
    if let Some(value) = replacement {
        out[0] = value;
    }
    let parts = parts.to_vec();
    validate_transformed_extensions(&parts)?;
    Ok(canonicalize_subtags(parts, out, script_done)?.join("-"))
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

fn validate_transformed_extensions(parts: &[&str]) -> Result<(), InvalidLanguageTag> {
    for (index, part) in parts.iter().enumerate() {
        if part.eq_ignore_ascii_case("x") {
            break;
        }
        if part.eq_ignore_ascii_case("t") {
            let end = parts[index + 1..]
                .iter()
                .position(|part| part.len() == 1)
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
        transformed_language_length(parts)?
    } else {
        0
    };
    validate_transformed_variants(&parts[..index])?;
    while index < parts.len() {
        let key = parts[index];
        if key.len() != 2 || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(InvalidLanguageTag);
        }
        index += 1;
        let start = index;
        while index < parts.len() && parts[index].len() != 2 {
            if !(3..=8).contains(&parts[index].len())
                || !parts[index].chars().all(|c| c.is_ascii_alphanumeric())
            {
                return Err(InvalidLanguageTag);
            }
            index += 1;
        }
        if start == index {
            return Err(InvalidLanguageTag);
        }
    }
    Ok(())
}

fn validate_transformed_variants(parts: &[&str]) -> Result<(), InvalidLanguageTag> {
    let mut seen = std::collections::HashSet::new();
    for part in parts {
        let variant = (5..=8).contains(&part.len())
            || (part.len() == 4 && part.as_bytes()[0].is_ascii_digit());
        if variant && !seen.insert(part.to_ascii_lowercase()) {
            return Err(InvalidLanguageTag);
        }
    }
    Ok(())
}

fn is_transformed_language(part: &str) -> bool {
    (2..=3).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphabetic())
        || (5..=8).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric())
}

fn transformed_language_length(parts: &[&str]) -> Result<usize, InvalidLanguageTag> {
    let mut index = 1;
    if parts
        .get(index)
        .is_some_and(|part| part.len() == 4 && part.chars().all(|c| c.is_ascii_alphabetic()))
    {
        index += 1;
    }
    if parts.get(index).is_some_and(|part| {
        (part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
            || (part.len() == 3 && part.chars().all(|c| c.is_ascii_digit()))
    }) {
        index += 1;
    }
    while parts.get(index).is_some_and(|part| {
        (5..=8).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric())
            || part.len() == 4
                && part.chars().next().is_some_and(|c| c.is_ascii_digit())
                && part.chars().skip(1).all(|c| c.is_ascii_alphanumeric())
    }) {
        index += 1;
    }
    Ok(index)
}

fn canonicalize_unicode_aliases(parts: &[&str]) -> Vec<String> {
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
    while *index < parts.len() && parts[*index].len() != 1 {
        let key = parts[*index].to_ascii_lowercase();
        result.push(key.clone());
        *index += 1;
        if key.len() != 2 {
            continue;
        }
        let start = *index;
        while *index < parts.len() && parts[*index].len() != 2 && parts[*index].len() != 1 {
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

fn unicode_alias(key: &str, values: &[&str]) -> Option<&'static str> {
    match (key, values) {
        ("ca", ["ethiopic", "amete", "alem"]) => Some("ethioaa"),
        ("ca", ["islamicc"]) => Some("islamic-civil"),
        ("ks", ["primary"]) => Some("level1"),
        ("ks", ["secondary"]) => Some("level2"),
        ("ks", ["tertiary"]) => Some("level3"),
        ("ks", ["quaternary" | "quarternary"]) => Some("level4"),
        ("ks", ["identical"]) => Some("identic"),
        ("ms", ["imperial"]) => Some("uksystem"),
        ("rg", ["no23"]) | ("sd", ["no23"]) => Some("no50"),
        ("rg", ["cn11"]) | ("sd", ["cn11"]) => Some("cnbj"),
        ("rg", ["cz10a"]) | ("sd", ["cz10a"]) => Some("cz110"),
        ("rg", ["fra"]) | ("sd", ["fra"]) => Some("frges"),
        ("rg", ["frg"]) | ("sd", ["frg"]) => Some("frges"),
        ("rg", ["lud"]) | ("sd", ["lud"]) => Some("lucl"),
        ("tz", ["cnckg"]) => Some("cnsha"),
        ("tz", ["eire"]) => Some("iedub"),
        ("tz", ["est"]) => Some("papty"),
        ("tz", ["gmt0"]) => Some("gmt"),
        ("tz", ["uct" | "zulu"]) => Some("utc"),
        _ => None,
    }
}

fn canonicalize_subtags(
    parts: Vec<&str>,
    mut out: Vec<String>,
    mut script_done: bool,
) -> Result<Vec<String>, InvalidLanguageTag> {
    validate_unicode_extension_keys(&parts)?;
    let aliased = canonicalize_unicode_aliases(&parts);
    let variant_aliased = canonicalize_variant_aliases(&aliased);
    let parts: Vec<&str> = variant_aliased.iter().map(String::as_str).collect();
    validate_extension_boundaries(&parts)?;
    let mut region_done = false;
    let mut extension = false;
    let four_letter_language = out.first().is_some_and(|language| language.len() == 4);
    let mut variants = std::collections::HashSet::new();
    for (index, part) in parts.into_iter().enumerate() {
        if part.is_empty() {
            return Err(InvalidLanguageTag);
        }
        if index == 0
            && four_letter_language
            && part.len() == 3
            && part
                .chars()
                .all(|character| character.is_ascii_alphabetic())
        {
            return Err(InvalidLanguageTag);
        }
        if extension {
            out.push(part.to_ascii_lowercase());
            continue;
        }
        if part.len() == 1 {
            out.push(part.to_ascii_lowercase());
            extension = true;
            continue;
        }
        if region_done && is_region_shape(part) {
            return Err(InvalidLanguageTag);
        }
        if is_variant_shape(part) && !variants.insert(part.to_ascii_lowercase()) {
            return Err(InvalidLanguageTag);
        }
        match classify_subtag(part, script_done, region_done) {
            Subtag::Script => {
                out.push(titlecase_script(part));
                script_done = true;
            }
            Subtag::Region => {
                out.push(canonical_region(part, &out));
                region_done = true;
            }
            Subtag::Variant => {
                out.push(part.to_ascii_lowercase());
            }
            Subtag::Extension if extension => out.push(part.to_ascii_lowercase()),
            Subtag::Extension => return Err(InvalidLanguageTag),
        }
    }
    let canonical = canonicalize_grandfathered(deprecated_to_preferred(out));
    Ok(reorder_extensions(canonical))
}

fn reorder_extensions(parts: Vec<String>) -> Vec<String> {
    let Some(start) = parts.iter().position(|part| part.len() == 1) else {
        let mut result = parts;
        reorder_base_variants(&mut result);
        return result;
    };
    let mut result = parts[..start].to_vec();
    reorder_base_variants(&mut result);
    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut index = start;
    while index < parts.len() {
        let next = if parts[index] == "x" {
            parts.len()
        } else {
            (index + 1..parts.len())
                .find(|candidate| parts[*candidate].len() == 1)
                .unwrap_or(parts.len())
        };
        let mut group = parts[index..next].to_vec();
        if group.first().is_some_and(|part| part == "t") {
            reorder_transformed_variants(&mut group);
        }
        groups.push(group);
        index = next;
    }
    groups.sort_by(|left, right| {
        let left_private = left.first().is_some_and(|part| part == "x");
        let right_private = right.first().is_some_and(|part| part == "x");
        left_private
            .cmp(&right_private)
            .then_with(|| left[0].cmp(&right[0]))
    });
    for group in groups {
        result.extend(group);
    }
    result
}

fn reorder_base_variants(parts: &mut [String]) {
    let mut index = 1;
    if parts.get(index).is_some_and(|part| part.len() == 4) {
        index += 1;
    }
    if parts.get(index).is_some_and(|part| is_region_shape(part)) {
        index += 1;
    }
    parts[index..].sort();
}

fn reorder_transformed_variants(group: &mut [String]) {
    for part in group.iter_mut() {
        if part == "names" {
            *part = "prprname".to_string();
        }
    }
    let mut index = 1;
    if let Some(language) = group.get_mut(index) {
        match language.as_str() {
            "iw" => *language = "he".to_string(),
            "in" => *language = "id".to_string(),
            "ji" => *language = "yi".to_string(),
            "mo" => *language = "ro".to_string(),
            "tl" => *language = "fil".to_string(),
            _ => {}
        }
    }
    if group.len() <= 2 {
        return;
    }
    if group
        .get(index)
        .is_some_and(|part| is_transformed_language(part))
    {
        index += 1;
        if let Some(offset) = group[index..]
            .iter()
            .position(|part| part.len() == 4 && part.chars().all(|c| c.is_ascii_alphabetic()))
        {
            let script = group[index + offset].clone();
            group[index..=index + offset].rotate_right(1);
            group[index] = script;
            index += 1;
        }
        if group.get(index).is_some_and(|part| {
            (part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
                || (part.len() == 3 && part.chars().all(|c| c.is_ascii_digit()))
        }) {
            index += 1;
        }
    }
    let variant_start = index;
    while let Some(part) = group.get(index) {
        if (5..=8).contains(&part.len()) || (part.len() == 4 && part.as_bytes()[0].is_ascii_digit())
        {
            index += 1;
        } else {
            break;
        }
    }
    group[variant_start..index].sort();
    if index < group.len() {
        let mut fields = Vec::new();
        let mut cursor = index;
        while cursor < group.len() {
            let end = (cursor + 1..group.len())
                .find(|candidate| group[*candidate].len() == 2)
                .unwrap_or(group.len());
            fields.push(group[cursor..end].to_vec());
            cursor = end;
        }
        fields.sort_by(|left, right| left[0].cmp(&right[0]));
        let mut cursor = index;
        for field in fields {
            let end = cursor + field.len();
            group[cursor..end].clone_from_slice(&field);
            cursor = end;
        }
    }
}

/// IANA Language Subtag Registry: deprecated primary language subtags
/// (Type: language, Subtag: deprecated) replaced with the preferred form
/// here for the currently supported language cases.
fn deprecated_to_preferred(mut parts: Vec<String>) -> Vec<String> {
    let preferred = match parts.first().map(String::as_str) {
        Some("cmn") => Some("zh"),
        Some("ji") => Some("yi"),
        Some("in") => Some("id"),
        Some("iw") => Some("he"),
        Some("mo") => Some("ro"),
        Some("tl") => Some("fil"),
        _ => None,
    };
    if let Some(language) = preferred {
        parts[0] = language.to_string();
    }
    parts
}

fn canonicalize_grandfathered(mut parts: Vec<String>) -> Vec<String> {
    // Grandfathered tag sgn-GR → gss (SignWriting of Greece).
    if parts.as_slice() == ["sgn", "GR"] {
        return vec!["gss".to_string()];
    }
    let Some((language, variant)) = (match parts.first().map(String::as_str) {
        Some("art") => Some(("jbo", "lojban")),
        Some("cel") => Some(("xtg", "gaulish")),
        Some("zh") => None,
        _ => return parts,
    }) else {
        return canonicalize_zh_grandfathered(parts);
    };
    let Some(index) = parts.iter().position(|part| part == variant) else {
        return parts;
    };
    parts[0] = language.to_string();
    parts.remove(index);
    parts
}

fn canonicalize_zh_grandfathered(mut parts: Vec<String>) -> Vec<String> {
    let Some(index) = parts
        .iter()
        .position(|part| matches!(part.as_str(), "guoyu" | "hakka" | "xiang"))
    else {
        return parts;
    };
    let language = match parts[index].as_str() {
        "guoyu" => "zh",
        "hakka" => "hak",
        _ => "hsn",
    };
    parts[0] = language.to_string();
    parts.remove(index);
    parts
}

fn is_variant_shape(part: &str) -> bool {
    let valid_length = (4..=8).contains(&part.len());
    let alphanumeric = part
        .chars()
        .all(|character| character.is_ascii_alphanumeric());
    let first = part.chars().next();
    let alpha_variant = part.len() == 4
        && part
            .chars()
            .all(|character| character.is_ascii_alphabetic())
        || (5..=8).contains(&part.len())
            && first.is_some_and(|character| character.is_ascii_alphabetic());
    let numeric_variant = first.is_some_and(|character| character.is_ascii_digit());
    valid_length && alphanumeric && (alpha_variant || numeric_variant)
}

fn validate_extension_boundaries(parts: &[&str]) -> Result<(), InvalidLanguageTag> {
    let mut index = 0;
    let mut seen: Vec<&str> = Vec::new();
    while index < parts.len() {
        if parts[index].len() != 1 {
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
        if index == parts.len() || parts[index].len() == 1 {
            return Err(InvalidLanguageTag);
        }
        while index < parts.len() && parts[index].len() != 1 {
            index += 1;
        }
    }
    Ok(())
}

fn is_region_shape(part: &str) -> bool {
    let alphabetic = part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic());
    let numeric = part.len() == 3 && part.chars().all(|c| c.is_ascii_digit());
    alphabetic || numeric
}

pub fn canonical_region(part: &str, emitted: &[String]) -> String {
    let region = part.to_ascii_uppercase();
    match region.as_str() {
        "CS" => "RS".to_string(),
        "NT" => "SA".to_string(),
        "554" => "NZ".to_string(),
        "SU" | "810"
            if emitted.first().is_some_and(|language| language == "hy")
                || emitted.iter().any(|subtag| subtag == "Armn") =>
        {
            "AM".to_string()
        }
        "DD" => "DE".to_string(),
        "SU" | "810" => "RU".to_string(),
        _ => region,
    }
}

fn validate_unicode_extension_keys(parts: &[&str]) -> Result<(), InvalidLanguageTag> {
    for (index, part) in parts.iter().enumerate() {
        if !part.eq_ignore_ascii_case("u") {
            continue;
        }
        for value in &parts[index + 1..] {
            if value.len() == 1 {
                break;
            }
            if value.len() == 2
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

fn canonicalize_variant_aliases(parts: &[String]) -> Vec<String> {
    let mut result = Vec::new();
    let mut index = 0;
    let mut extension = false;
    while index < parts.len() {
        if parts[index].len() == 1 {
            extension = true;
        }
        if !extension
            && parts[index].eq_ignore_ascii_case("hepburn")
            && parts
                .get(index + 1)
                .is_some_and(|part| part.eq_ignore_ascii_case("heploc"))
        {
            result.push("alalc97".to_string());
            index += 2;
        } else {
            result.push(parts[index].to_ascii_lowercase());
            index += 1;
        }
    }
    result
}

pub fn titlecase_script(part: &str) -> String {
    let mut chars = part.chars();
    let first = chars.next().map_or(String::new(), |value| {
        value.to_ascii_uppercase().to_string()
    });
    format!("{first}{}", chars.as_str().to_ascii_lowercase())
}

enum Subtag {
    Script,
    Region,
    Variant,
    Extension,
}

fn classify_subtag(part: &str, script_done: bool, region_done: bool) -> Subtag {
    let all_alpha = part.chars().all(|c| c.is_ascii_alphabetic());
    let all_digit = part.chars().all(|c| c.is_ascii_digit());
    if region_done && part.len() == 4 && all_alpha {
        return Subtag::Extension;
    }
    if !script_done && !region_done && part.len() == 4 && all_alpha {
        Subtag::Script
    } else if !region_done && ((part.len() == 2 && all_alpha) || (part.len() == 3 && all_digit)) {
        Subtag::Region
    } else if is_variant_shape(part) {
        Subtag::Variant
    } else {
        Subtag::Extension
    }
}

pub fn language_alias(language: String) -> String {
    match language.as_str() {
        "aar" => "aa".to_string(),
        "ces" => "cs".to_string(),
        "heb" => "he".to_string(),
        "iw" => "he".to_string(),
        "in" => "id".to_string(),
        "ji" => "yi".to_string(),
        "tl" => "fil".to_string(),
        "mo" => "ro".to_string(),
        other => other.to_string(),
    }
}
