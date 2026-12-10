//! The iterative JSON parser: containers, keys, literals and strings over any unit form.

use super::*;

mod number;
use number::JsonNumber;

/// A parse of `units` into `builder`'s values, iterative as V8's `JsonParser` is, so nesting
/// is bounded by memory rather than the native stack. Containers gather their members on
/// two stacks the whole parse shares, so each takes exactly its members' storage once. The
/// builder lends the stacks (`JsonBuilder::stacks`) and takes them back when the parse ends.
pub(super) struct JsonParser<'a, 'b, T, B: JsonBuilder> {
    units: &'a [T],
    index: usize,
    builder: &'b mut B,
    values: Vec<B::Value>,
    keys: Vec<B::Key>,
    frames: Vec<JsonFrame<B::Layout>>,
}

/// The stacks go back to the builder whether the parse finished or stopped at an error.
impl<T, B: JsonBuilder> Drop for JsonParser<'_, '_, T, B> {
    fn drop(&mut self) {
        let stacks = JsonStacks {
            values: std::mem::take(&mut self.values),
            keys: std::mem::take(&mut self.keys),
            frames: std::mem::take(&mut self.frames),
        };
        self.builder.keep_stacks(stacks);
    }
}

impl<'a, 'b, T: JsonUnit, B: JsonBuilder> JsonParser<'a, 'b, T, B> {
    pub(super) fn new(units: &'a [T], builder: &'b mut B) -> Self {
        let JsonStacks {
            values,
            keys,
            frames,
        } = builder.stacks();
        Self {
            units,
            index: 0,
            builder,
            values,
            keys,
            frames,
        }
    }

    /// The JSON text that is all of the units.
    #[inline]
    pub(super) fn parse(mut self) -> Result<B::Value, JsonParseError> {
        let value = self.root_value()?;
        match self.token() {
            None => Ok(value),
            Some(_) => Err(self.error(JsonSyntax::NonWhitespaceAfter)),
        }
    }

    /// The JSON text the units start with, and the units it spans.
    #[inline]
    pub(super) fn parse_prefix(mut self) -> Result<(B::Value, usize), JsonParseError> {
        let value = self.root_value()?;
        Ok((value, self.index))
    }

    /// The JSON value at the current unit, which the parse moves past. The frames leave the
    /// parser meanwhile, so a frame's layout and the parser are borrowed apart.
    #[inline]
    pub(super) fn root_value(&mut self) -> Result<B::Value, JsonParseError> {
        let mut frames = std::mem::take(&mut self.frames);
        let value = self.value(&mut frames);
        self.frames = frames;
        value
    }

    /// `root_value`, gathering containers on `frames`: each value opened is completed, and the
    /// completed value that is the root's ends the parse.
    pub(super) fn value(
        &mut self,
        frames: &mut Vec<JsonFrame<B::Layout>>,
    ) -> Result<B::Value, JsonParseError> {
        loop {
            let value = match self.open(frames)? {
                JsonOpened::Container => continue,
                JsonOpened::Value(value) => value,
            };
            if let JsonCompleted::Root(value) = self.complete(frames, value)? {
                return Ok(value);
            }
        }
    }

    /// Starts the value at the current unit, which the parse moves past: a primitive or an
    /// empty container is complete, and a container with members is opened on `frames`.
    pub(super) fn open(
        &mut self,
        frames: &mut Vec<JsonFrame<B::Layout>>,
    ) -> Result<JsonOpened<B::Value>, JsonParseError> {
        let class = self.token().map(byte_class);
        let start = self.index;
        let value = match class {
            Some(JsonByteClass::ObjectStart) => return self.open_object(frames),
            Some(JsonByteClass::ArrayStart) => return self.open_array(frames),
            Some(JsonByteClass::Quote) => {
                let text = self.string()?;
                self.builder.string(text)
            }
            Some(JsonByteClass::Minus | JsonByteClass::Digit) => match self.number()? {
                JsonNumber::Integer(value) => self.builder.integer(value),
                JsonNumber::Float(value) => self.builder.number(value),
            },
            Some(JsonByteClass::Null) => self.literal(b"null", JsonLiteral::Null)?,
            Some(JsonByteClass::True) => self.literal(b"true", JsonLiteral::True)?,
            Some(JsonByteClass::False) => self.literal(b"false", JsonLiteral::False)?,
            _ => return Err(self.error(JsonSyntax::Unexpected)),
        };
        Ok(JsonOpened::Value(self.with_source(value, start)))
    }

    /// `value` of the primitive that starts at unit `start`, with its source range when the
    /// builder keeps source text.
    #[inline(always)]
    pub(super) fn with_source(&mut self, value: B::Value, start: usize) -> B::Value {
        if B::KEEPS_SOURCE {
            self.builder.primitive(value, start..self.index)
        } else {
            value
        }
    }

    /// The layout of the innermost object `frames` hold: the one a new object is a member of.
    fn enclosing_layout(frames: &[JsonFrame<B::Layout>]) -> Option<&B::Layout> {
        frames.iter().rev().find_map(|frame| match frame {
            JsonFrame::Object { layout, .. } => Some(layout),
            JsonFrame::Array { .. } => None,
        })
    }

    /// Opens the object at the current unit: an empty object is complete, and an object with
    /// members is opened on `frames`, its first key read.
    pub(super) fn open_object(
        &mut self,
        frames: &mut Vec<JsonFrame<B::Layout>>,
    ) -> Result<JsonOpened<B::Value>, JsonParseError> {
        self.index += 1;
        let layout = self.builder.layout(Self::enclosing_layout(frames));
        let (values, keys) = (self.values.len(), self.keys.len());
        // One read of the next token decides both the empty object and the first key, which
        // `quoted_key` takes from the quote already read.
        match self.token() {
            Some(JSON_OBJECT_END) => {
                self.index += 1;
                let value = self.builder.object(
                    layout,
                    self.keys.drain(keys..),
                    self.values.drain(values..),
                );
                return Ok(JsonOpened::Value(value));
            }
            Some(JSON_QUOTE) => {}
            _ => return Err(self.error(JsonSyntax::ExpectedPropertyNameOrBrace)),
        }
        // The frame holds the layout its keys advance in place: a copy made right after
        // their stores would read them back through memory.
        frames.push(JsonFrame::Object {
            values,
            keys,
            layout,
        });
        let Some(JsonFrame::Object { layout, .. }) = frames.last_mut() else {
            unreachable!("the frame is an object's")
        };
        self.quoted_key(layout)?;
        Ok(JsonOpened::Container)
    }

    /// Opens the array at the current unit: an empty array is complete, and an array with
    /// members is opened on `frames`.
    pub(super) fn open_array(
        &mut self,
        frames: &mut Vec<JsonFrame<B::Layout>>,
    ) -> Result<JsonOpened<B::Value>, JsonParseError> {
        self.index += 1;
        let values = self.values.len();
        if self.token() == Some(JSON_ARRAY_END) {
            self.index += 1;
            let value = self.builder.array(self.values.drain(values..));
            return Ok(JsonOpened::Value(value));
        }
        frames.push(JsonFrame::Array { values });
        Ok(JsonOpened::Container)
    }

    /// Hands the completed `value` to the innermost container on `frames`, which takes it as
    /// its next member. A container the value closes is complete in turn, so the value moves
    /// up the frames until a comma leaves a container for its next member, or no frame is left.
    pub(super) fn complete(
        &mut self,
        frames: &mut Vec<JsonFrame<B::Layout>>,
        mut value: B::Value,
    ) -> Result<JsonCompleted<B::Value>, JsonParseError> {
        loop {
            let Some(frame) = frames.last_mut() else {
                return Ok(JsonCompleted::Root(value));
            };
            let token = self.token();
            self.values.push(value);
            value = match (frame, token) {
                (JsonFrame::Array { .. }, Some(JSON_COMMA)) => {
                    self.index += 1;
                    return Ok(JsonCompleted::Member);
                }
                (JsonFrame::Array { values }, Some(JSON_ARRAY_END)) => {
                    self.index += 1;
                    let values = *values;
                    frames.pop();
                    self.builder.array(self.values.drain(values..))
                }
                (JsonFrame::Array { .. }, _) => {
                    return Err(self.error(JsonSyntax::ExpectedCommaOrBracket));
                }
                (JsonFrame::Object { layout, .. }, Some(JSON_COMMA)) => {
                    self.index += 1;
                    self.member_key(layout, JsonSyntax::ExpectedDoubleQuotedPropertyName)?;
                    return Ok(JsonCompleted::Member);
                }
                (JsonFrame::Object { .. }, Some(JSON_OBJECT_END)) => self.close_object(frames),
                (JsonFrame::Object { .. }, _) => {
                    return Err(self.error(JsonSyntax::ExpectedCommaOrBrace));
                }
            };
        }
    }

    /// Closes the object on top of `frames` at its `}`, which the parse moves past: the
    /// object of its gathered keys and values.
    pub(super) fn close_object(&mut self, frames: &mut Vec<JsonFrame<B::Layout>>) -> B::Value {
        self.index += 1;
        let Some(JsonFrame::Object {
            values,
            keys,
            layout,
        }) = frames.pop()
        else {
            unreachable!("the frame is an object's")
        };
        self.builder
            .object(layout, self.keys.drain(keys..), self.values.drain(values..))
    }

    /// `syntax` at the current unit.
    #[cold]
    #[inline]
    pub(super) fn error(&self, syntax: JsonSyntax) -> JsonParseError {
        JsonParseError {
            syntax,
            position: self.index,
        }
    }

    /// A member's key and its colon, which extend `layout`; `missing` when no key starts here.
    #[inline(always)]
    pub(super) fn member_key(
        &mut self,
        layout: &mut B::Layout,
        missing: JsonSyntax,
    ) -> Result<(), JsonParseError> {
        if self.token() != Some(JSON_QUOTE) {
            return Err(self.error(missing));
        }
        self.quoted_key(layout)
    }

    /// `member_key` of a key whose opening quote is the current unit, which the caller read.
    #[inline(always)]
    pub(super) fn quoted_key(&mut self, layout: &mut B::Layout) -> Result<(), JsonParseError> {
        let text = &self.units[self.index + 1..];
        let key = match self
            .builder
            .expected_key(layout, |key| T::starts_key(text, key))
        {
            Some((key, length)) => {
                self.index += length + QUOTE_UNITS;
                key
            }
            None => {
                let text = self.string()?;
                self.builder.key(layout, text.units())
            }
        };
        self.keys.push(key);
        if self.token() != Some(JSON_COLON) {
            return Err(self.error(JsonSyntax::ExpectedColon));
        }
        self.index += 1;
        Ok(())
    }

    /// A literal, whose first unit the caller matched.
    pub(super) fn literal(
        &mut self,
        expected: &[u8],
        value: JsonLiteral,
    ) -> Result<B::Value, JsonParseError> {
        if !T::starts_with_ascii(&self.units[self.index..], expected) {
            return Err(self.literal_mismatch(expected));
        }
        self.index += expected.len();
        Ok(self.builder.literal(value))
    }

    /// The error of `literal` at the first unit that differs from `expected`, or at the end of
    /// the text when it ends first.
    #[cold]
    pub(super) fn literal_mismatch(&self, expected: &[u8]) -> JsonParseError {
        let matched = self.units[self.index..]
            .iter()
            .zip(expected)
            .take_while(|(unit, byte)| unit.unit() == u16::from(**byte))
            .count();
        JsonParseError {
            syntax: JsonSyntax::Unexpected,
            position: self.index + matched,
        }
    }

    /// A string's code units, from its opening quote, which the caller matched: a run of the
    /// source when it has no escapes. Inline, so the run reaches the builder in registers.
    #[inline(always)]
    pub(super) fn string(&mut self) -> Result<JsonStringUnits<'a>, JsonParseError> {
        self.index += 1;
        let units = self.units;
        let start = self.index;
        let run = T::string_run_length(&units[start..]);
        if let Some(length) = run
            && units[start + length].unit() == JSON_QUOTE
        {
            self.index = start + length + 1;
            return Ok(T::run(&units[start..start + length]));
        }
        self.escaped_string()
    }

    /// `string` of a string with escapes, or of none, from its first unit.
    #[cold]
    pub(super) fn escaped_string(&mut self) -> Result<JsonStringUnits<'a>, JsonParseError> {
        let units = self.units;
        let mut output = Vec::new();
        loop {
            let run = &units[self.index..];
            let length = T::string_run_length(run).unwrap_or(run.len());
            T::extend_units(&run[..length], &mut output);
            self.index += length;
            match self.peek() {
                Some(JSON_QUOTE) => {
                    self.index += 1;
                    return Ok(JsonStringUnits::Made(output));
                }
                Some(JSON_ESCAPE) => {
                    self.index += 1;
                    self.escape(&mut output)?;
                }
                Some(_) => return Err(self.error(JsonSyntax::BadControlCharacter)),
                None => return Err(self.error(JsonSyntax::UnterminatedString)),
            }
        }
    }

    /// The escape after a backslash.
    pub(super) fn escape(&mut self, output: &mut Vec<u16>) -> Result<(), JsonParseError> {
        let Some(unit) = self.peek() else {
            return Err(self.error(JsonSyntax::Unexpected));
        };
        if unit == b'u' as u16 {
            self.index += 1;
            output.push(self.hex_escape()?);
            return Ok(());
        }
        let Some(escaped) = simple_escape(unit) else {
            return Err(self.error(JsonSyntax::BadEscape));
        };
        self.index += 1;
        output.push(escaped);
        Ok(())
    }

    pub(super) fn hex_escape(&mut self) -> Result<u16, JsonParseError> {
        let mut value = 0;
        for _ in 0..JSON_HEX_ESCAPE_DIGITS {
            let Some(digit) = self.peek().and_then(hex_digit) else {
                return Err(self.error(JsonSyntax::BadUnicodeEscape));
            };
            self.index += 1;
            value = value * HEXADECIMAL_RADIX as u16 + digit;
        }
        Ok(value)
    }

    /// The next unit past whitespace, which the parse moves past.
    #[inline(always)]
    pub(super) fn token(&mut self) -> Option<u16> {
        match self.peek() {
            Some(unit) if byte_class(unit) == JsonByteClass::Whitespace => {
                self.token_after_whitespace()
            }
            unit => unit,
        }
    }

    /// The next unit after the run of whitespace at the current unit, which the parse moves
    /// past. Whitespace is one or two bytes in most JSON, so the run is scanned in place.
    #[inline]
    pub(super) fn token_after_whitespace(&mut self) -> Option<u16> {
        self.index += T::whitespace_run_length(&self.units[self.index..]);
        self.peek()
    }

    #[inline(always)]
    pub(super) fn take_if(&mut self, expected: u8) -> bool {
        if self.peek() == Some(u16::from(expected)) {
            self.index += 1;
            true
        } else {
            false
        }
    }

    #[inline(always)]
    pub(super) fn peek(&self) -> Option<u16> {
        self.units.get(self.index).map(|unit| unit.unit())
    }
}

/// What the escape letters that stand for one unit each unescape to (`simple_escape`).
const JSON_LETTER_ESCAPES: [(u8, u16); 5] = [
    (b'b', JSON_BACKSPACE),
    (b'f', JSON_FORM_FEED),
    (b'n', LINE_FEED),
    (b'r', CARRIAGE_RETURN),
    (b't', b'\t' as u16),
];

/// The unit an escape of `unit` after a backslash stands for, bar `\u`, which takes hex digits.
/// The quote, the backslash and the slash stand for themselves.
fn simple_escape(unit: u16) -> Option<u16> {
    if unit == JSON_QUOTE || unit == JSON_ESCAPE || unit == b'/' as u16 {
        return Some(unit);
    }
    JSON_LETTER_ESCAPES
        .iter()
        .find(|(letter, _)| u16::from(*letter) == unit)
        .map(|&(_, escaped)| escaped)
}

fn hex_digit(unit: u16) -> Option<u16> {
    match unit {
        value if (b'0' as u16..=b'9' as u16).contains(&value) => Some(value - b'0' as u16),
        value if (b'a' as u16..=b'f' as u16).contains(&value) => {
            Some(value - b'a' as u16 + JSON_HEX_LETTER_VALUE_START)
        }
        value if (b'A' as u16..=b'F' as u16).contains(&value) => {
            Some(value - b'A' as u16 + JSON_HEX_LETTER_VALUE_START)
        }
        _ => None,
    }
}
