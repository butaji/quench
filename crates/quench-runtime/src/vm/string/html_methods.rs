//! `String.prototype`'s HTML methods (Annex B): each one's name, element tag and attribute as
//! data, and the lookup that finds a native's row.

use super::*;

pub(super) struct StringHtmlMethod {
    pub(super) name: &'static str,
    pub(super) native: Native,
    pub(super) tag: &'static str,
    pub(super) attribute: Option<&'static str>,
}

pub(super) const STRING_HTML_METHODS: &[StringHtmlMethod] = &[
    StringHtmlMethod {
        name: "anchor",
        native: Native::StringAnchor,
        tag: "a",
        attribute: Some("name"),
    },
    StringHtmlMethod {
        name: "big",
        native: Native::StringBig,
        tag: "big",
        attribute: None,
    },
    StringHtmlMethod {
        name: "blink",
        native: Native::StringBlink,
        tag: "blink",
        attribute: None,
    },
    StringHtmlMethod {
        name: "bold",
        native: Native::StringBold,
        tag: "b",
        attribute: None,
    },
    StringHtmlMethod {
        name: "fixed",
        native: Native::StringFixed,
        tag: "tt",
        attribute: None,
    },
    StringHtmlMethod {
        name: "fontcolor",
        native: Native::StringFontcolor,
        tag: "font",
        attribute: Some("color"),
    },
    StringHtmlMethod {
        name: "fontsize",
        native: Native::StringFontsize,
        tag: "font",
        attribute: Some("size"),
    },
    StringHtmlMethod {
        name: "italics",
        native: Native::StringItalics,
        tag: "i",
        attribute: None,
    },
    StringHtmlMethod {
        name: "link",
        native: Native::StringLink,
        tag: "a",
        attribute: Some("href"),
    },
    StringHtmlMethod {
        name: "small",
        native: Native::StringSmall,
        tag: "small",
        attribute: None,
    },
    StringHtmlMethod {
        name: "strike",
        native: Native::StringStrike,
        tag: "strike",
        attribute: None,
    },
    StringHtmlMethod {
        name: "sub",
        native: Native::StringSub,
        tag: "sub",
        attribute: None,
    },
    StringHtmlMethod {
        name: "sup",
        native: Native::StringSup,
        tag: "sup",
        attribute: None,
    },
];

pub(super) const HTML_ATTRIBUTE_QUOTE: u16 = b'"' as u16;
pub(super) const HTML_QUOTE_ENTITY: &str = "&quot;";

#[inline]
pub(super) fn string_html_method(native: Native) -> Option<&'static StringHtmlMethod> {
    STRING_HTML_METHODS
        .iter()
        .find(|method| method.native == native)
}
