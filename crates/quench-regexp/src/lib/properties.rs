//! Unicode property escapes: resolving a property to a matcher over code points.
use super::*;
use icu_properties::{props, PropertyParser};

const SURROGATE_FIRST: u32 = 0xD800;
const SURROGATE_LAST: u32 = 0xDFFF;

/// The letter-case categories, by their short and long names: a case-folding match reads them as
/// the letters of either case.
pub(super) const LETTER_CASE_CATEGORY_NAMES: &[&str] =
    &["Lu", "Ll", "Uppercase_Letter", "Lowercase_Letter"];

/// The CJK ideograph blocks that the `Han` script names.
const HAN_RANGES: &[(u32, u32)] = &[(0x3400, 0x4DBF), (0x4E00, 0x9FFF), (0x20000, 0x2FA1F)];

pub fn property_matches(name: &str, value: Option<&str>, character: u32) -> bool {
    resolved_property_matches(
        compile_property_matcher(name, value),
        name,
        value,
        character,
    )
}

/// `property_matches` with the ICU matcher for `name`/`value` already resolved.
pub(super) fn resolved_property_matches(
    matcher: Option<PropertyMatcher>,
    name: &str,
    value: Option<&str>,
    character: u32,
) -> bool {
    if (SURROGATE_FIRST..=SURROGATE_LAST).contains(&character) {
        return surrogate_property_matches(name, value);
    }
    let Some(character) = char::from_u32(character) else {
        return false;
    };
    match matcher {
        Some(matcher) => matcher.matches(character),
        None => unresolved_property_matches(name, value, character),
    }
}

/// The properties that have no ICU matcher, decided on the character itself.
fn unresolved_property_matches(name: &str, value: Option<&str>, character: char) -> bool {
    match (name, value) {
        ("Script", Some("Latin")) | ("Script_Extensions", Some("Latin")) => {
            character.is_ascii_alphabetic()
        }
        ("Script", Some("Han")) | ("Script_Extensions", Some("Han")) => {
            ranges_contain(HAN_RANGES, u32::from(character))
        }
        _ => general_property_matches(name, value, character),
    }
}

fn general_property_matches(name: &str, value: Option<&str>, character: char) -> bool {
    match (name, value) {
        ("ASCII", _) => character.is_ascii(),
        ("Any", _) => true,
        ("Assigned", _) => {
            character.is_alphabetic()
                || character.is_numeric()
                || character.is_ascii_punctuation()
                || character.is_whitespace()
        }
        ("White_Space", _) | ("space", _) => character.is_whitespace(),
        ("ASCII_Hex_Digit", _) | ("AHex", _) | ("Hex_Digit", _) => character.is_ascii_hexdigit(),
        _ => category_property_matches(name, value, character),
    }
}

fn category_property_matches(name: &str, value: Option<&str>, character: char) -> bool {
    match (name, value) {
        ("Letter", _) | ("Alphabetic", _) | ("Alpha", _) | ("L", _) => character.is_alphabetic(),
        ("General_Category", Some("Letter")) => character.is_alphabetic(),
        ("Number", _) | ("N", _) | ("Decimal_Number", _) | ("Nd", _) => character.is_numeric(),
        ("Lowercase_Letter", _) | ("Ll", _) => character.is_lowercase(),
        ("General_Category", Some("Lowercase_Letter" | "Ll")) => character.is_lowercase(),
        ("Uppercase_Letter", _) | ("Lu", _) => character.is_uppercase(),
        ("General_Category", Some("Uppercase_Letter" | "Lu")) => character.is_uppercase(),
        _ => false,
    }
}

pub(super) fn surrogate_property_matches(name: &str, value: Option<&str>) -> bool {
    matches!(
        (name, value),
        ("Any", _)
            | ("Assigned", _)
            | ("C" | "Other", None)
            | (
                "General_Category" | "gc",
                Some("C" | "Cs" | "Other" | "Surrogate")
            )
            | (
                "Script" | "sc" | "Script_Extensions" | "scx",
                Some("Unknown" | "Zzzz")
            )
    )
}

#[derive(Clone, Copy)]
pub struct PropertyMatcher {
    kind: PropertyMatcherKind,
}

#[derive(Clone, Copy)]
pub(super) enum PropertyMatcherKind {
    Any,
    Assigned,
    Script(icu_properties::props::Script),
    ScriptExtensions(icu_properties::props::Script),
    ScriptRanges(&'static [(u32, u32)]),
    GeneralCategory(icu_properties::props::GeneralCategory),
    GeneralCategoryGroup(icu_properties::props::GeneralCategoryGroup),
    Binary(fn(char) -> bool),
}

/// Whether `value` lies in one of the inclusive `ranges`.
fn ranges_contain(ranges: &[(u32, u32)], value: u32) -> bool {
    ranges
        .iter()
        .any(|&(start, end)| (start..=end).contains(&value))
}

impl PropertyMatcher {
    pub fn matches(self, character: char) -> bool {
        use icu_properties::{script::ScriptWithExtensions, CodePointMapData};
        match self.kind {
            PropertyMatcherKind::Any => true,
            PropertyMatcherKind::Assigned => {
                CodePointMapData::<props::GeneralCategory>::new().get(character)
                    != props::GeneralCategory::Unassigned
            }
            PropertyMatcherKind::Script(target) => {
                CodePointMapData::<props::Script>::new().get(character) == target
            }
            PropertyMatcherKind::ScriptExtensions(target) => {
                ScriptWithExtensions::new().has_script(character, target)
            }
            PropertyMatcherKind::ScriptRanges(ranges) => {
                ranges_contain(ranges, u32::from(character))
            }
            PropertyMatcherKind::GeneralCategory(target) => {
                CodePointMapData::<props::GeneralCategory>::new().get(character) == target
            }
            PropertyMatcherKind::GeneralCategoryGroup(target) => {
                target.contains(CodePointMapData::<props::GeneralCategory>::new().get(character))
            }
            PropertyMatcherKind::Binary(matcher) => matcher(character),
        }
    }
}

pub(super) fn binary_property_matches<P: icu_properties::props::BinaryProperty>(
    character: char,
) -> bool {
    icu_properties::CodePointSetData::new::<P>().contains(character)
}

/// One row per binary property: the names it goes by, and its matcher.
macro_rules! binary_property_table {
    ($( $($property:literal)|+ => $kind:ident),* $(,)?) => {
        &[ $( (&[$($property),+] as &[&str], binary_property_matches::<props::$kind> as fn(char) -> bool), )* ]
    };
}

const BINARY_PROPERTIES: &[(&[&str], fn(char) -> bool)] = binary_property_table!(
    "ASCII_Hex_Digit" | "AHex" => AsciiHexDigit,
    "Alphabetic" | "Alpha" => Alphabetic,
    "Bidi_Control" | "Bidi_C" => BidiControl,
    "Bidi_Mirrored" | "Bidi_M" => BidiMirrored,
    "Case_Ignorable" | "CI" => CaseIgnorable,
    "Cased" => Cased,
    "Changes_When_Casefolded" | "CWCF" => ChangesWhenCasefolded,
    "Changes_When_Casemapped" | "CWCM" => ChangesWhenCasemapped,
    "Changes_When_Lowercased" | "CWL" => ChangesWhenLowercased,
    "Changes_When_NFKC_Casefolded" | "CWKCF" => ChangesWhenNfkcCasefolded,
    "Changes_When_Titlecased" | "CWT" => ChangesWhenTitlecased,
    "Changes_When_Uppercased" | "CWU" => ChangesWhenUppercased,
    "Dash" => Dash,
    "Deprecated" | "Dep" => Deprecated,
    "Default_Ignorable_Code_Point" | "DI" => DefaultIgnorableCodePoint,
    "Diacritic" | "Dia" => Diacritic,
    "Emoji" => Emoji,
    "Emoji_Component" | "EComp" => EmojiComponent,
    "Emoji_Modifier" | "EMod" => EmojiModifier,
    "Emoji_Modifier_Base" | "EBase" => EmojiModifierBase,
    "Emoji_Presentation" | "EPres" => EmojiPresentation,
    "Extended_Pictographic" | "ExtPict" => ExtendedPictographic,
    "Extender" | "Ext" => Extender,
    "Grapheme_Base" | "Gr_Base" => GraphemeBase,
    "Grapheme_Extend" | "Gr_Ext" => GraphemeExtend,
    "Hex_Digit" | "Hex" => HexDigit,
    "ID_Continue" | "IDC" => IdContinue,
    "ID_Start" | "IDS" => IdStart,
    "Ideographic" | "Ideo" => Ideographic,
    "IDS_Binary_Operator" | "IDSB" => IdsBinaryOperator,
    "IDS_Trinary_Operator" | "IDST" => IdsTrinaryOperator,
    "Join_Control" | "Join_C" => JoinControl,
    "Logical_Order_Exception" | "LOE" => LogicalOrderException,
    "Lowercase" | "Lower" => Lowercase,
    "Math" => Math,
    "Noncharacter_Code_Point" | "NChar" => NoncharacterCodePoint,
    "Pattern_Syntax" | "Pat_Syn" => PatternSyntax,
    "Pattern_White_Space" | "Pat_WS" => PatternWhiteSpace,
    "Quotation_Mark" | "QMark" => QuotationMark,
    "Radical" => Radical,
    "Regional_Indicator" | "RI" => RegionalIndicator,
    "Sentence_Terminal" | "STerm" => SentenceTerminal,
    "Soft_Dotted" | "SD" => SoftDotted,
    "Terminal_Punctuation" | "Term" => TerminalPunctuation,
    "Unified_Ideograph" | "UIdeo" => UnifiedIdeograph,
    "Uppercase" | "Upper" => Uppercase,
    "Variation_Selector" | "VS" => VariationSelector,
    "White_Space" | "space" | "WSpace" => WhiteSpace,
    "XID_Continue" | "XIDC" => XidContinue,
    "XID_Start" | "XIDS" => XidStart,
);

fn binary_property_kind(name: &str) -> Option<PropertyMatcherKind> {
    BINARY_PROPERTIES
        .iter()
        .find(|(names, _)| names.contains(&name))
        .map(|&(_, matches)| PropertyMatcherKind::Binary(matches))
}

fn script_kind(name: &str, value: Option<&str>) -> Option<PropertyMatcherKind> {
    let new_ranges = value.and_then(|value| {
        NEW_UNICODE_SCRIPTS
            .iter()
            .find(|script| script.aliases.contains(&value))
            .map(|script| script.ranges)
    });
    if let Some(ranges) = new_ranges {
        return Some(PropertyMatcherKind::ScriptRanges(ranges));
    }
    let script = PropertyParser::<props::Script>::new().get_loose(value?)?;
    Some(if matches!(name, "Script" | "sc") {
        PropertyMatcherKind::Script(script)
    } else {
        PropertyMatcherKind::ScriptExtensions(script)
    })
}

fn general_category_kind(value: &str) -> Option<PropertyMatcherKind> {
    match PropertyParser::<props::GeneralCategory>::new().get_loose(value) {
        Some(target) => Some(PropertyMatcherKind::GeneralCategory(target)),
        None => PropertyParser::<props::GeneralCategoryGroup>::new()
            .get_loose(value)
            .map(PropertyMatcherKind::GeneralCategoryGroup),
    }
}

pub fn compile_property_matcher(name: &str, value: Option<&str>) -> Option<PropertyMatcher> {
    let kind = match name {
        "Any" => PropertyMatcherKind::Any,
        "Assigned" => PropertyMatcherKind::Assigned,
        "Script" | "sc" | "Script_Extensions" | "scx" => script_kind(name, value)?,
        "General_Category" | "gc" => general_category_kind(value?)?,
        _ => binary_property_kind(name)?,
    };
    Some(PropertyMatcher { kind })
}
