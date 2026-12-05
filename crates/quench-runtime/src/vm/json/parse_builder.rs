//! What a JSON parse makes of each value, and the parses that only check their text.

use super::*;

/// Parses `text` with `builder`, in the form the string holds: an ASCII or Latin-1 string's
/// bytes need no widening, and decoded text whose units are not made parses from its UTF-8,
/// whose error positions are then counted in UTF-16 units.
pub(super) fn parse_json_text<B: JsonBuilder>(
    text: &JsString,
    builder: &mut B,
) -> Result<B::Value, JsonParseError> {
    if let Some(host) = text.unflattened_host() {
        return JsonParser::new(Utf8Byte::of(host), builder)
            .parse()
            .map_err(|error| JsonParseError {
                position: String::from_utf8_lossy(&host.as_bytes()[..error.position])
                    .encode_utf16()
                    .count(),
                ..error
            });
    }
    match text.units() {
        Units::Ascii(bytes) => JsonParser::new(bytes, builder).parse(),
        Units::Latin1(bytes) => JsonParser::new(Latin1::of(bytes), builder).parse(),
        Units::Wide(units) => JsonParser::new(units, builder).parse(),
    }
}

/// What opening a value leads to: a container opened on the frames, or a complete value.
pub(super) enum JsonOpened<V> {
    Container,
    Value(V),
}

/// What completing a value leads to: the root's value, or the next member of a container.
pub(super) enum JsonCompleted<V> {
    Root(V),
    Member,
}

/// What a parse makes of each JSON value: heap values, and, when a reviver walks the parse, the
/// snapshot of it (`JsonRevivalBuilder`).
pub(super) trait JsonBuilder {
    type Value;
    type Key;
    /// What an object's keys so far determine of the object, which each key advances.
    type Layout;
    /// Whether primitives keep their source text (`primitive`).
    const KEEPS_SOURCE: bool;
    fn literal(&mut self, value: JsonLiteral) -> Self::Value;
    fn number(&mut self, value: f64) -> Self::Value;
    fn integer(&mut self, value: i32) -> Self::Value;
    fn string(&mut self, units: JsonStringUnits<'_>) -> Self::Value;
    /// The layout of an object before its first key, within the object of `parent` when
    /// it is a member's value, directly or within arrays.
    fn layout(&mut self, parent: Option<&Self::Layout>) -> Self::Layout;
    /// The key `layout` expects next, when `matches` its text, an ASCII key that needs no
    /// escape, with its text's length; `layout` then takes the key.
    fn expected_key(
        &mut self,
        layout: &mut Self::Layout,
        matches: impl Fn(&[u8]) -> bool,
    ) -> Option<(Self::Key, usize)>;
    /// The key of `units`, which extends `layout`.
    fn key(&mut self, layout: &mut Self::Layout, units: Units<'_>) -> Self::Key;
    fn array(&mut self, values: std::vec::Drain<'_, Self::Value>) -> Self::Value;
    /// An object of `layout`, of `keys` and their `values`, in source order.
    fn object(
        &mut self,
        layout: Self::Layout,
        keys: std::vec::Drain<'_, Self::Key>,
        values: std::vec::Drain<'_, Self::Value>,
    ) -> Self::Value;
    /// A primitive whose token spans `source` of the text parsed, which a reviver's context
    /// exposes; called only when `KEEPS_SOURCE`.
    fn primitive(&mut self, value: Self::Value, source: Range<usize>) -> Self::Value;
    /// The empty stacks a parse gathers members on: a builder that parses again lends its own.
    fn stacks(&mut self) -> JsonStacks<Self::Value, Self::Key, Self::Layout> {
        JsonStacks::with_room()
    }
    /// The stacks a parse finished with, which a builder that parses again keeps.
    fn keep_stacks(&mut self, _stacks: JsonStacks<Self::Value, Self::Key, Self::Layout>) {}
}

#[derive(Clone, Copy)]
pub(super) enum JsonLiteral {
    Null,
    True,
    False,
}

/// The key an object literal takes as its prototype rather than as a property
/// (`__proto__: value`), which JSON.parse takes as a property.
const PROTO_KEY: &str = "__proto__";

/// Checks the JSON text of a data script's literal (`compile::data_literal`), keeping no
/// values: the text is an array or object literal with the value JSON.parse gives it unless
/// a key is `PROTO_KEY`. It also checks a `JSON.rawJSON` text's syntax.
pub(super) struct JsonLiteralCheck {
    pub(super) proto_key: bool,
}

impl JsonBuilder for JsonLiteralCheck {
    type Value = ();
    type Key = ();
    type Layout = ();
    const KEEPS_SOURCE: bool = false;
    fn literal(&mut self, _value: JsonLiteral) {}
    fn number(&mut self, _value: f64) {}
    fn integer(&mut self, _value: i32) {}
    fn string(&mut self, _units: JsonStringUnits<'_>) {}
    fn layout(&mut self, _parent: Option<&()>) {}
    fn expected_key(
        &mut self,
        _layout: &mut (),
        _matches: impl Fn(&[u8]) -> bool,
    ) -> Option<((), usize)> {
        None
    }
    fn key(&mut self, _layout: &mut (), units: Units<'_>) {
        self.proto_key |=
            units.len() == PROTO_KEY.len() && units.iter().eq(PROTO_KEY.encode_utf16());
    }
    fn array(&mut self, _values: std::vec::Drain<'_, ()>) {}
    fn object(
        &mut self,
        _layout: (),
        _keys: std::vec::Drain<'_, ()>,
        _values: std::vec::Drain<'_, ()>,
    ) {
    }
    fn primitive(&mut self, _value: (), _source: Range<usize>) {}
}

/// The bytes of the JSON array or object text `text` starts with, when the array or object
/// literal of that text evaluates to the value JSON.parse gives it: no key is `PROTO_KEY`.
pub fn json_literal_length(text: &str) -> Option<usize> {
    if !text.starts_with(['[', '{']) {
        return None;
    }
    let mut check = JsonLiteralCheck { proto_key: false };
    let (_, length) = JsonParser::new(Utf8Byte::of(text), &mut check)
        .parse_prefix()
        .ok()?;
    (!check.proto_key).then_some(length)
}
