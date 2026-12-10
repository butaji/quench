use super::{
    JsString, JsonBuilder, JsonLiteral, JsonParser, JsonStringUnits, JsonUnit, Range, Units,
    WORD_BYTES, write_json_string,
};

/// Keeps each string's value and the source range of the primitive the parse reports.
struct PrimitiveSpans(Option<Range<usize>>);

impl JsonBuilder for PrimitiveSpans {
    type Value = JsString;
    type Key = ();
    type Layout = ();
    const KEEPS_SOURCE: bool = true;
    fn literal(&mut self, _value: JsonLiteral) -> JsString {
        JsString::from_text("")
    }
    fn number(&mut self, _value: f64) -> JsString {
        JsString::from_text("")
    }
    fn integer(&mut self, _value: i32) -> JsString {
        JsString::from_text("")
    }
    fn string(&mut self, units: JsonStringUnits<'_>) -> JsString {
        JsString::from_unit_run(units.units())
    }
    fn layout(&mut self, _parent: Option<&()>) {}
    fn expected_key(
        &mut self,
        _layout: &mut (),
        _matches: impl Fn(&[u8]) -> bool,
    ) -> Option<((), usize)> {
        None
    }
    fn key(&mut self, _layout: &mut (), _units: Units<'_>) {}
    fn array(&mut self, _values: std::vec::Drain<'_, JsString>) -> JsString {
        JsString::from_text("")
    }
    fn object(
        &mut self,
        _layout: (),
        _keys: std::vec::Drain<'_, ()>,
        _values: std::vec::Drain<'_, JsString>,
    ) -> JsString {
        JsString::from_text("")
    }
    fn primitive(&mut self, value: JsString, source: Range<usize>) -> JsString {
        self.0 = Some(source);
        value
    }
}

#[test]
fn byte_string_runs_end_where_each_byte_scan_ends() {
    // Every byte value at every position of two 16-byte blocks, a word and past them,
    // after every prefix byte class, as the per-unit definition finds it.
    let fill = [b'a', 0x7f, 0x80, 0xff, b' ', b'!'];
    for &prefix in &fill {
        for length in 0..(4 * WORD_BYTES + 3) {
            for position in 0..=length {
                for ending in 0..=u8::MAX {
                    let mut units = vec![prefix; length];
                    if position < length {
                        units[position] = ending;
                    }
                    let expected = units.iter().position(|unit| unit.ends_string_run());
                    assert_eq!(
                        <u8 as JsonUnit>::string_run_length(&units),
                        expected,
                        "prefix {prefix:#x} length {length} position {position} byte {ending:#x}"
                    );
                }
            }
        }
    }
}

#[test]
fn wide_string_runs_end_where_each_unit_scan_ends() {
    // Units that end no run before, and a spread of units that do, at every position of
    // three 8-unit blocks and a partial one, as the per-unit definition finds it.
    let fill = [b'a' as u16, 0x00e9, 0x3042, 0xd83e, b' ' as u16, 0x0100];
    let endings: Vec<u16> = (0..=0x7f_u16)
        .chain([0x80, 0xe9, 0x3042, 0xd800, 0xffff])
        .collect();
    for &prefix in &fill {
        for length in 0..(3 * 8 + 3) {
            for position in 0..=length {
                for &ending in &endings {
                    let mut units = vec![prefix; length];
                    if position < length {
                        units[position] = ending;
                    }
                    let expected = units.iter().position(|unit| unit.ends_string_run());
                    assert_eq!(
                        <u16 as JsonUnit>::string_run_length(&units),
                        expected,
                        "prefix {prefix:#x} length {length} position {position} unit {ending:#x}"
                    );
                }
            }
        }
    }
}

#[test]
fn json_string_writer_preserves_lone_surrogates() {
    let value = JsString::from_units(&[0xD800, b'a' as u16, 0xDC00]);
    let mut output = Vec::new();
    write_json_string(&value, &mut output);
    assert_eq!(output, b"\"\\ud800a\\udc00\"");
}

#[test]
fn json_string_writer_keeps_surrogate_pairs_as_scalars() {
    let value = JsString::from_units(&[0xD83E, 0xDD80]);
    let mut output = Vec::new();
    write_json_string(&value, &mut output);
    assert_eq!(output, "\"🦀\"".as_bytes());
}

#[test]
fn json_parser_keeps_escaped_surrogate_units() {
    let source = r#""\ud800a\udc00""#;
    let units = source.encode_utf16().collect::<Vec<_>>();
    let mut spans = PrimitiveSpans(None);
    let value = JsonParser::new(&units, &mut spans).parse().unwrap();
    let source = spans.0.expect("the primitive's source range");
    assert_eq!(Units::Wide(&units[..]).slice(source), units);
    assert_eq!(value.units(), &[0xD800, b'a' as u16, 0xDC00]);
}
