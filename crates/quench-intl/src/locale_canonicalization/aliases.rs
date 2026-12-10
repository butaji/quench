use super::*;

/// IANA Language Subtag Registry: deprecated primary language subtags
/// (Type: language, Subtag: deprecated) replaced with the preferred form
/// here for the currently supported language cases.
pub(super) fn deprecated_to_preferred(mut parts: Vec<String>) -> Vec<String> {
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

pub(super) fn canonicalize_grandfathered(mut parts: Vec<String>) -> Vec<String> {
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

/// The two variant subtags `hepburn heploc`, which canonicalize to one `alalc97`.
const HEPBURN_HEPLOC_PAIR: usize = 2;

pub(super) fn canonicalize_variant_aliases(parts: &[String]) -> Vec<String> {
    let mut result = Vec::new();
    let mut index = 0;
    let mut extension = false;
    while index < parts.len() {
        if parts[index].len() == SINGLETON_LENGTH {
            extension = true;
        }
        if !extension
            && parts[index].eq_ignore_ascii_case("hepburn")
            && parts
                .get(index + 1)
                .is_some_and(|part| part.eq_ignore_ascii_case("heploc"))
        {
            result.push("alalc97".to_string());
            index += HEPBURN_HEPLOC_PAIR;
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
