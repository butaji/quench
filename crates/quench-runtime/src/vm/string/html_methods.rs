//! `String.prototype`'s HTML methods (Annex B): each one's name, element tag and attribute as
//! data, and the lookup that finds a native's row.

use super::*;

pub(super) struct StringHtmlMethod {
    pub(super) name: Atom,
    pub(super) native: Native,
    pub(super) tag: &'static str,
    pub(super) attribute: Option<&'static str>,
}

pub(super) const STRING_HTML_METHODS: &[StringHtmlMethod] = &[
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("anchor"),
        native: Native::StringAnchor,
        tag: "a",
        attribute: Some("name"),
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("big"),
        native: Native::StringBig,
        tag: "big",
        attribute: None,
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("blink"),
        native: Native::StringBlink,
        tag: "blink",
        attribute: None,
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("bold"),
        native: Native::StringBold,
        tag: "b",
        attribute: None,
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("fixed"),
        native: Native::StringFixed,
        tag: "tt",
        attribute: None,
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("fontcolor"),
        native: Native::StringFontcolor,
        tag: "font",
        attribute: Some("color"),
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("fontsize"),
        native: Native::StringFontsize,
        tag: "font",
        attribute: Some("size"),
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("italics"),
        native: Native::StringItalics,
        tag: "i",
        attribute: None,
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("link"),
        native: Native::StringLink,
        tag: "a",
        attribute: Some("href"),
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("small"),
        native: Native::StringSmall,
        tag: "small",
        attribute: None,
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("strike"),
        native: Native::StringStrike,
        tag: "strike",
        attribute: None,
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("sub"),
        native: Native::StringSub,
        tag: "sub",
        attribute: None,
    },
    StringHtmlMethod {
        name: crate::vm::static_atoms::static_atom!("sup"),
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
