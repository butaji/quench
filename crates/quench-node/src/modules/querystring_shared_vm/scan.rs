//! `querystring.parse`: Node's single-pass scanner over the input's code units, and the
//! decoding of each pair it finds.
use super::*;

/// The decoder `parse` applies to an encoded key or value: Node's own `unescape`, or another.
#[derive(Clone, Copy)]
enum Decoder {
    Own,
    Custom(RootId),
}

impl Decoder {
    /// `decodeStr`: the decoder, falling back to `QueryString.unescape(s, true)` when it throws.
    fn decode(
        self,
        c: &mut Context<'_>,
        module: RootId,
        units: &[u16],
    ) -> Result<Vec<u16>, RootedError> {
        let text = c.string_units_rooted(units);
        match self {
            Decoder::Own => unescape_units(c, text, false),
            Decoder::Custom(function) => {
                let undefined = c.undefined();
                match c.call_rooted(function, undefined, &[text]) {
                    Ok(decoded) => c.to_string_code_units(decoded),
                    Err(_) => {
                        let unescape = c.get_named_property_rooted(module, quench_runtime::static_name!("unescape"))?;
                        let yes = c.boolean(true);
                        let decoded = c.call_rooted(unescape, undefined, &[text, yes])?;
                        c.to_string_code_units(decoded)
                    }
                }
            }
        }
    }
}

/// `addKeyVal`: a repeated key collects its values in an array.
#[allow(clippy::too_many_arguments)]
fn add_pair(
    c: &mut Context<'_>,
    result: RootId,
    module: RootId,
    key: &[u16],
    value: &[u16],
    key_encoded: bool,
    value_encoded: bool,
    decoder: Decoder,
) -> Result<(), RootedError> {
    let key = if !key.is_empty() && key_encoded {
        decoder.decode(c, module, key)?
    } else {
        key.to_vec()
    };
    let value = if !value.is_empty() && value_encoded {
        decoder.decode(c, module, value)?
    } else {
        value.to_vec()
    };
    let key = c.string_units_rooted(&key);
    let value = c.string_units_rooted(&value);
    let current = c.get_property_rooted(result, key)?;
    if type_of(c, current) == ValueType::Undefined {
        c.set_property_rooted(result, key, value, result)?;
    } else if c.is_array_rooted(current)? {
        let length = c.get_named_property_rooted(current, quench_runtime::static_name!("length"))?;
        c.set_property_rooted(current, length, value, current)?;
    } else {
        let pair = c.array_rooted(&[current, value])?;
        c.set_property_rooted(result, key, pair, result)?;
    }
    Ok(())
}

/// A `%XX` escape's length, counting its `%`.
const ESCAPE_LENGTH: u32 = 3;

fn is_hex(unit: u16) -> bool {
    hex_value(unit).is_some()
}

/// Advances a key's or value's `%XX` detection by one unit (Node's `encodeCheck`): `%` starts an
/// escape and two hex digits follow it; `true` reports the unit that completes it.
fn detect_escape(encode_check: &mut u32, unit: u16) -> bool {
    if unit == PERCENT {
        *encode_check = 1;
        false
    } else if *encode_check > 0 && is_hex(unit) {
        *encode_check += 1;
        *encode_check == ESCAPE_LENGTH
    } else {
        *encode_check = 0;
        false
    }
}

/// Appends the units since `last` up to `index` and then `plus` for the `+` at `index`, and
/// restarts the run after it.
fn flush_plus(buf: &mut Vec<u16>, units: &[u16], last: &mut usize, index: usize, plus: &[u16]) {
    if *last < index {
        buf.extend_from_slice(&units[*last..index]);
    }
    buf.extend_from_slice(plus);
    *last = index + 1;
}

/// What one `parse` call reads from its arguments, fixed while the scanner runs.
struct ParseInput {
    separator: Vec<u16>,
    equals: Vec<u16>,
    plus: Vec<u16>,
    custom: bool,
    decoder: Decoder,
    module: RootId,
    result: RootId,
}

/// The scanner's state between code units: where the current run starts, how much of the
/// separator and the equals sequence has matched, the pending key and value, and the
/// `maxKeys` budget.
struct Scan {
    last: usize,
    separator_index: usize,
    equals_index: usize,
    encode_check: u32,
    key: Vec<u16>,
    value: Vec<u16>,
    key_encoded: bool,
    value_encoded: bool,
    pairs: f64,
}

impl Scan {
    fn new(pairs: f64, custom: bool) -> Scan {
        Scan {
            last: 0,
            separator_index: 0,
            equals_index: 0,
            encode_check: 0,
            key: Vec::new(),
            value: Vec::new(),
            key_encoded: custom,
            value_encoded: custom,
            pairs,
        }
    }

    /// The unit matched the separator's next unit; the pair ends once the separator is complete.
    fn separator_unit(
        &mut self,
        c: &mut Context<'_>,
        input: &ParseInput,
        units: &[u16],
        index: usize,
    ) -> Result<bool, RootedError> {
        self.separator_index += 1;
        if self.separator_index == input.separator.len() {
            self.end_pair(c, input, units, index)
        } else {
            Ok(false)
        }
    }

    /// A complete separator ends the pair; `true` when the `maxKeys` budget is spent.
    fn end_pair(
        &mut self,
        c: &mut Context<'_>,
        input: &ParseInput,
        units: &[u16],
        index: usize,
    ) -> Result<bool, RootedError> {
        let end = index + 1 - self.separator_index;
        if self.equals_index < input.equals.len() {
            if self.last < end {
                self.key.extend_from_slice(&units[self.last..end]);
            } else if self.key.is_empty() {
                return Ok(self.skip_empty_key(index));
            }
        } else if self.last < end {
            self.value.extend_from_slice(&units[self.last..end]);
        }
        self.emit_pair(c, input)?;
        Ok(self.finish_pair(input, index))
    }

    /// Counts a pair against `maxKeys`; `true` when the budget is spent.
    fn spend_pair(&mut self) -> bool {
        self.pairs -= 1.0;
        self.pairs == 0.0
    }

    /// A separator with no key before it is skipped; `true` when the budget is spent.
    fn skip_empty_key(&mut self, index: usize) -> bool {
        if self.spend_pair() {
            return true;
        }
        self.restart_after(index);
        false
    }

    /// Clears the stored pair after it was emitted; `true` when the budget is spent.
    fn finish_pair(&mut self, input: &ParseInput, index: usize) -> bool {
        if self.spend_pair() {
            return true;
        }
        self.key_encoded = input.custom;
        self.value_encoded = input.custom;
        self.key.clear();
        self.value.clear();
        self.encode_check = 0;
        self.restart_after(index);
        false
    }

    fn restart_after(&mut self, index: usize) {
        self.last = index + 1;
        self.separator_index = 0;
        self.equals_index = 0;
    }

    fn emit_pair(&self, c: &mut Context<'_>, input: &ParseInput) -> Result<(), RootedError> {
        add_pair(
            c,
            input.result,
            input.module,
            &self.key,
            &self.value,
            self.key_encoded,
            self.value_encoded,
            input.decoder,
        )
    }

    /// A unit that is not the separator's next unit: it belongs to the key while the equals
    /// sequence is pending, and to the value after it.
    fn other_unit(&mut self, input: &ParseInput, units: &[u16], index: usize) {
        self.separator_index = 0;
        if self.equals_index < input.equals.len() {
            self.key_unit(input, units, index);
        } else {
            self.value_unit(input, units, index);
        }
    }

    fn key_unit(&mut self, input: &ParseInput, units: &[u16], index: usize) {
        let unit = units[index];
        if input.equals[self.equals_index] == unit {
            self.equals_index += 1;
            if self.equals_index == input.equals.len() {
                let end = index + 1 - self.equals_index;
                if self.last < end {
                    self.key.extend_from_slice(&units[self.last..end]);
                }
                self.encode_check = 0;
                self.last = index + 1;
            }
            return;
        }
        self.equals_index = 0;
        if !self.key_encoded && detect_escape(&mut self.encode_check, unit) {
            self.key_encoded = true;
        }
        if unit == PLUS {
            flush_plus(&mut self.key, units, &mut self.last, index, &input.plus);
        }
    }

    fn value_unit(&mut self, input: &ParseInput, units: &[u16], index: usize) {
        let unit = units[index];
        if unit == PLUS {
            flush_plus(&mut self.value, units, &mut self.last, index, &input.plus);
        } else if !self.value_encoded && detect_escape(&mut self.encode_check, unit) {
            self.value_encoded = true;
        }
    }

    /// Takes the units after the last separator into the pair they belong to; `false` when no
    /// pair is left to store.
    fn collect_tail(&mut self, input: &ParseInput, units: &[u16]) -> bool {
        if self.last < units.len() {
            if self.equals_index < input.equals.len() {
                self.key.extend_from_slice(&units[self.last..]);
            } else if self.separator_index < input.separator.len() {
                self.value.extend_from_slice(&units[self.last..]);
            }
            true
        } else {
            !(self.equals_index == 0 && self.key.is_empty())
        }
    }
}

/// `maxKeys` (a non-positive value means no limit) and the `decodeURIComponent` option, which
/// replaces `default_decoder`.
fn max_keys_and_decoder(
    c: &mut Context<'_>,
    options: RootId,
    default_decoder: RootId,
) -> Result<(f64, RootId), RootedError> {
    let mut pairs = DEFAULT_MAX_KEYS;
    let mut decoder = default_decoder;
    if c.truthy_rooted(options)? {
        let max_keys = c.get_named_property_rooted(options, quench_runtime::static_name!("maxKeys"))?;
        if let Some(max_keys) = c.rooted_value(max_keys).and_then(|value| value.as_number()) {
            pairs = if max_keys > 0.0 { max_keys } else { -1.0 };
        }
        let custom = c.get_named_property_rooted(options, quench_runtime::static_name!("decodeURIComponent"))?;
        if c.is_callable_rooted(custom)? {
            decoder = custom;
        }
    }
    Ok((pairs, decoder))
}

/// The separators, decoder and `maxKeys` budget `parse` reads from its arguments.
fn parse_setup(
    c: &mut Context<'_>,
    args: &[RootId],
    result: RootId,
) -> Result<(ParseInput, f64), RootedError> {
    let separator_units = separator(c, args, SEPARATOR_ARGUMENT, DEFAULT_SEPARATOR)?;
    let equals_units = separator(c, args, EQUALS_ARGUMENT, DEFAULT_EQUALS)?;
    let options = arg(c, args, OPTIONS_ARGUMENT);
    let codecs = codecs(c)?;
    let own_decoder = c.get_named_property_rooted(codecs.module, quench_runtime::static_name!("unescape"))?;
    let (pairs, decoder) = max_keys_and_decoder(c, options, own_decoder)?;
    let custom = !c.strict_equal_rooted(decoder, codecs.unescape)?;
    let plus: Vec<u16> = if custom {
        "%20".encode_utf16().collect()
    } else {
        vec![u16::from(SPACE)]
    };
    let decoder = if custom {
        Decoder::Custom(decoder)
    } else {
        Decoder::Own
    };
    let input = ParseInput {
        separator: separator_units,
        equals: equals_units,
        plus,
        custom,
        decoder,
        module: codecs.module,
        result,
    };
    Ok((input, pairs))
}

/// `querystring.parse(qs, sep, eq, options)`, Node's single-pass scanner.
pub(crate) fn parse(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input_value = arg(c, args, 0);
    let result = c.null_object_rooted()?;
    let units = match c.string_code_units(input_value)? {
        Some(units) if !units.is_empty() => units,
        _ => return Ok(result),
    };
    let (input, pairs) = parse_setup(c, args, result)?;
    let mut scan = Scan::new(pairs, input.custom);
    for (index, &unit) in units.iter().enumerate() {
        let done = if input.separator.get(scan.separator_index) == Some(&unit) {
            scan.separator_unit(c, &input, &units, index)?
        } else {
            scan.other_unit(&input, &units, index);
            false
        };
        if done {
            return Ok(result);
        }
    }
    if scan.collect_tail(&input, &units) {
        scan.emit_pair(c, &input)?;
    }
    Ok(result)
}
