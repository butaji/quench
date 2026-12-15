use super::*;
use quench_intl::CollatorCaseFirst;
use quench_temporal::OptionEnum;

const UNICODE_KEY_LENGTH: usize = 2;
const UNICODE_DEFAULT_COLLATION: &str = "default";
const THAI_LANGUAGE: &str = "th";

pub(super) fn normalize_collator_locale(
    locale: &str,
    request: CollatorRequest,
) -> ResolvedCollatorOptions {
    let parts = locale.split('-').collect::<Vec<_>>();
    let private_use = parts
        .iter()
        .position(|part| part.eq_ignore_ascii_case("x"))
        .unwrap_or(parts.len());
    let unicode = parts[..private_use]
        .iter()
        .position(|part| part.eq_ignore_ascii_case("u"));
    let Some(unicode) = unicode else {
        return resolve_without_extension(locale, request);
    };
    let extension_end = parts
        .iter()
        .enumerate()
        .skip(unicode + 1)
        .find_map(|(index, part)| (part.len() == 1).then_some(index))
        .unwrap_or(parts.len());
    let keywords = UnicodeKeywords::parse(&parts[unicode + 1..extension_end]);
    let settings = ExtensionSettings::resolve(locale, &request, &keywords);
    let keep = retained_keywords(keywords, locale, &request, &settings);
    ResolvedCollatorOptions {
        locale: join_unicode_locale(&parts, unicode, extension_end, keep),
        collation: settings.collation,
        numeric: settings.numeric,
        case_first: settings.case_first,
        ignore_punctuation: settings.ignore_punctuation,
        usage: request.usage,
        sensitivity: request.sensitivity,
    }
}

fn resolve_without_extension(locale: &str, request: CollatorRequest) -> ResolvedCollatorOptions {
    ResolvedCollatorOptions {
        locale: locale.to_owned(),
        collation: resolve_collation(locale, request.collation.as_deref(), None),
        ignore_punctuation: locale_ignore_punctuation(
            locale,
            request.ignore_punctuation,
            &request.overrides,
        ),
        numeric: request.numeric,
        case_first: request.case_first,
        usage: request.usage,
        sensitivity: request.sensitivity,
    }
}

fn resolve_collation(locale: &str, requested: Option<&str>, extension: Option<&str>) -> String {
    let supported = |value: &&str| quench_intl::collation_supported(locale, value);
    requested
        .filter(supported)
        .or_else(|| extension.filter(supported))
        .unwrap_or(UNICODE_DEFAULT_COLLATION)
        .to_owned()
}

fn locale_ignore_punctuation(locale: &str, requested: bool, overrides: &CollatorOverrides) -> bool {
    if overrides.ignore_punctuation {
        requested
    } else {
        locale.starts_with("th-") || locale == THAI_LANGUAGE
    }
}

struct UnicodeKeywords(Vec<(String, Vec<String>)>);

impl UnicodeKeywords {
    fn parse(extension: &[&str]) -> Self {
        // Leading parts before the first key are attributes, which do not affect resolution.
        let mut cursor = extension
            .iter()
            .position(|part| part.len() == UNICODE_KEY_LENGTH)
            .unwrap_or(extension.len());
        let mut keys = Vec::new();
        while cursor < extension.len() {
            let key = extension[cursor].to_ascii_lowercase();
            cursor += 1;
            let start = cursor;
            while cursor < extension.len() && extension[cursor].len() != UNICODE_KEY_LENGTH {
                cursor += 1;
            }
            keys.push((
                key,
                extension[start..cursor]
                    .iter()
                    .map(|part| (*part).to_owned())
                    .collect(),
            ));
        }
        Self(keys)
    }

    fn get(&self, key: &str) -> Option<&[String]> {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_slice())
    }
}

struct ExtensionSettings {
    numeric: bool,
    case_first: CollatorCaseFirst,
    ignore_punctuation: bool,
    collation: String,
    extension_collation: Option<String>,
    extension_numeric: bool,
}

impl ExtensionSettings {
    fn resolve(locale: &str, request: &CollatorRequest, keywords: &UnicodeKeywords) -> Self {
        let mut numeric = request.numeric;
        let mut case_first = request.case_first;
        if !request.overrides.numeric
            && let Some(value) = keywords.get("kn")
        {
            numeric = value.first().is_none_or(|value| value == "true");
        }
        if !request.overrides.case_first
            && let Some(value) = keywords.get("kf")
            && let Some(value) = value.first()
            && let Some(parsed) = CollatorCaseFirst::from_spelling(value)
        {
            case_first = parsed;
        }
        let extension_collation = keywords.get("co").and_then(|value| value.first()).cloned();
        let extension_numeric = keywords
            .get("kn")
            .is_some_and(|value| value.first().is_none_or(|value| value == "true"));
        let collation = resolve_collation(
            locale,
            request.collation.as_deref(),
            extension_collation.as_deref(),
        );
        Self {
            numeric,
            case_first,
            ignore_punctuation: locale_ignore_punctuation(
                locale,
                request.ignore_punctuation,
                &request.overrides,
            ),
            collation,
            extension_collation,
            extension_numeric,
        }
    }
}

struct KeywordContext<'a> {
    overrides: &'a CollatorOverrides,
    numeric: bool,
    case_first: CollatorCaseFirst,
    collation: &'a str,
    requested: Option<&'a str>,
    requested_supported: bool,
    extension_collation: Option<&'a str>,
    extension_numeric: bool,
}

fn retained_keywords(
    keywords: UnicodeKeywords,
    locale: &str,
    request: &CollatorRequest,
    settings: &ExtensionSettings,
) -> Vec<(String, Vec<String>)> {
    let requested = request.collation.as_deref();
    let context = KeywordContext {
        overrides: &request.overrides,
        numeric: settings.numeric,
        case_first: settings.case_first,
        collation: &settings.collation,
        requested,
        requested_supported: requested
            .is_some_and(|value| quench_intl::collation_supported(locale, value)),
        extension_collation: settings.extension_collation.as_deref(),
        extension_numeric: settings.extension_numeric,
    };
    let has_numeric_extension = keywords.get("kn").is_some();
    let mut keep = keywords
        .0
        .into_iter()
        .filter_map(|(key, values)| keep_keyword(key, values, &context))
        .collect::<Vec<_>>();
    if request.overrides.numeric
        && settings.numeric
        && settings.extension_numeric
        && has_numeric_extension
        && !keep.iter().any(|(key, _)| key == "kn")
    {
        keep.push(("kn".into(), Vec::new()));
    }
    keep
}

fn keep_keyword(
    key: String,
    values: Vec<String>,
    context: &KeywordContext,
) -> Option<(String, Vec<String>)> {
    match key.as_str() {
        "co" => keep_collation_keyword(key, values, context),
        "kn" => keep_numeric_keyword(key, values, context),
        "kf" => keep_case_first_keyword(key, values, context),
        _ => None,
    }
}

fn keep_collation_keyword(
    key: String,
    values: Vec<String>,
    context: &KeywordContext,
) -> Option<(String, Vec<String>)> {
    let superseded = context.collation == UNICODE_DEFAULT_COLLATION
        || (context.requested_supported && context.requested != context.extension_collation);
    (!superseded).then_some((key, values))
}

fn keep_numeric_keyword(
    key: String,
    values: Vec<String>,
    context: &KeywordContext,
) -> Option<(String, Vec<String>)> {
    if context.overrides.numeric && context.numeric != context.extension_numeric {
        None
    } else if values.first().is_some_and(|value| value == "true") {
        Some((key, Vec::new()))
    } else {
        Some((key, values))
    }
}

fn keep_case_first_keyword(
    key: String,
    values: Vec<String>,
    context: &KeywordContext,
) -> Option<(String, Vec<String>)> {
    let superseded = context.overrides.case_first
        && values
            .first()
            .is_some_and(|value| CollatorCaseFirst::from_spelling(value) != Some(context.case_first));
    (!superseded).then_some((key, values))
}

fn join_unicode_locale(
    parts: &[&str],
    unicode: usize,
    extension_end: usize,
    keep: Vec<(String, Vec<String>)>,
) -> String {
    // Unicode extension attributes are accepted but do not affect resolution.
    let mut suffix = Vec::new();
    for (key, values) in keep {
        suffix.push(key);
        suffix.extend(values);
    }
    let mut resolved = parts[..unicode].join("-");
    if !suffix.is_empty() {
        resolved.push_str("-u-");
        resolved.push_str(&suffix.join("-"));
    }
    if extension_end < parts.len() {
        resolved.push('-');
        resolved.push_str(&parts[extension_end..].join("-"));
    }
    resolved
}
