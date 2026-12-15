//! A container's entries: `formatEntries` by its formatter, arrays with their holes, typed
//! arrays, collections, array buffers, promises and weak collections, and the array index
//! helpers they share.

use super::options::Sorted;
use super::primitives::primitive_text;
use super::text::{plural, push_remaining};
use super::*;
use crate::modules::console_shared_vm::ENTRY_INDENTATION;
use crate::modules::js::number_option;
use quench_runtime::{BuiltinData, PromiseSnapshot};

/// `numberRegExp`'s largest array index: arrays hold at most 2^32 - 1 elements.
const MAX_ARRAY_INDEX: f64 = (quench_runtime::units::MAX_ARRAY_LENGTH - 1) as f64;
/// A key/value pair in a map iterator's flat entry list takes this many slots.
const KEY_VALUE_WIDTH: usize = 2;

impl Inspector {
    /// `formatEntries`: the container's own entries, by the formatter `formatRaw` chose.
    pub(super) fn format_entries(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
        formatter: &Formatter,
        braces: &mut (String, String),
    ) -> Result<Vec<String>, RootedError> {
        match formatter {
            Formatter::None => Ok(Vec::new()),
            Formatter::Array => self.format_array(c, value, recurse_times),
            Formatter::TypedArray { length } => {
                self.format_typed_array(c, value, *length, recurse_times)
            }
            Formatter::Set(entries) => self.format_set_entries(c, entries, recurse_times, false),
            Formatter::Map(entries) => self.format_map_pairs(c, entries, recurse_times),
            Formatter::Iterator => self.format_iterator_entries(c, value, recurse_times, braces),
            Formatter::ArrayBuffer => self.format_array_buffer(c, value),
            Formatter::Promise => self.format_promise(c, value, recurse_times),
            Formatter::WeakCollection { map } => {
                self.format_weak_entries(c, value, recurse_times, *map)
            }
        }
    }

    /// `formatMap`: each `key => value` pair, its entries indented.
    fn format_map_pairs(
        &mut self,
        c: &mut Context<'_>,
        entries: &[(RootId, RootId)],
        recurse_times: usize,
    ) -> Result<Vec<String>, RootedError> {
        let shown = self.shown(entries.len());
        self.indentation += ENTRY_INDENTATION;
        let mut output = Vec::with_capacity(shown + 1);
        for &(key, entry) in &entries[..shown] {
            let key = self.format_value(c, key, recurse_times, false)?;
            let entry = self.format_value(c, entry, recurse_times, false)?;
            output.push(format!("{key} => {entry}"));
        }
        self.indentation -= ENTRY_INDENTATION;
        push_remaining(&mut output, entries.len() - shown);
        Ok(output)
    }

    /// `formatIterator` for a map or set iterator: the entries it has left, and its braces
    /// named `Entries` when it yields pairs.
    fn format_iterator_entries(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
        braces: &mut (String, String),
    ) -> Result<Vec<String>, RootedError> {
        let Some(preview) = c.collection_preview_rooted(value)? else {
            return Ok(Vec::new());
        };
        if preview.is_key_value {
            if let Some(start) = braces.0.strip_suffix(" Iterator] {") {
                braces.0 = format!("{start} Entries] {{");
            }
            self.format_map_entries(c, &preview.entries, recurse_times, false)
        } else {
            self.format_set_entries(c, &preview.entries, recurse_times, false)
        }
    }

    /// `formatArrayBuffer`: the bytes in hex, up to the shown count.
    fn format_array_buffer(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
    ) -> Result<Vec<String>, RootedError> {
        let detached = get(c, value, "detached")?;
        if c.rooted_value(detached).and_then(|value| value.as_bool()) == Some(true) {
            return Ok(vec![self.stylize(c, "(detached)", "special")?]);
        }
        let bytes = match c.builtin_data_rooted(value)? {
            Some(BuiltinData::Bytes { bytes, .. }) => bytes,
            _ => Vec::new(),
        };
        let shown = self.shown(bytes.len());
        let mut text = bytes[..shown]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(" ");
        let remaining = bytes.len() - shown;
        if remaining > 0 {
            text.push_str(&format!(" ... {remaining} more byte{}", plural(remaining)));
        }
        let contents = self.stylize(c, "[Uint8Contents]", "special")?;
        Ok(vec![format!("{contents}: <{text}>")])
    }

    /// `formatPromise`: the settled value, or `<pending>`; a rejection is marked.
    fn format_promise(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
    ) -> Result<Vec<String>, RootedError> {
        let (result, rejected) = match c.promise_snapshot_rooted(value)? {
            None | Some(PromiseSnapshot::Pending) => {
                return Ok(vec![self.stylize(c, "<pending>", "special")?]);
            }
            Some(PromiseSnapshot::Fulfilled(result)) => (result, false),
            Some(PromiseSnapshot::Rejected(result)) => (result, true),
        };
        self.indentation += ENTRY_INDENTATION;
        let text = self.format_value(c, result, recurse_times, false)?;
        self.indentation -= ENTRY_INDENTATION;
        Ok(vec![if rejected {
            format!("{} {text}", self.stylize(c, "<rejected>", "special")?)
        } else {
            text
        }])
    }

    /// `formatWeakCollection`: its entries only with `showHidden`.
    fn format_weak_entries(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
        map: bool,
    ) -> Result<Vec<String>, RootedError> {
        if !self.options.show_hidden {
            return Ok(vec![self.stylize(c, "<items unknown>", "special")?]);
        }
        let entries = c
            .collection_preview_rooted(value)?
            .map(|preview| preview.entries)
            .unwrap_or_default();
        if map {
            self.format_map_entries(c, &entries, recurse_times, true)
        } else {
            self.format_set_entries(c, &entries, recurse_times, true)
        }
    }

    /// How many entries of a container of `length` are shown.
    pub(super) fn shown(&self, length: usize) -> usize {
        self.options.max_array_length.max(0.0).min(length as f64) as usize
    }

    /// `formatSet` and `formatSetIterInner`.
    pub(super) fn format_set_entries(
        &mut self,
        c: &mut Context<'_>,
        entries: &[RootId],
        recurse_times: usize,
        weak: bool,
    ) -> Result<Vec<String>, RootedError> {
        let shown = self.shown(entries.len());
        self.indentation += ENTRY_INDENTATION;
        let mut output = Vec::with_capacity(shown + 1);
        for &entry in &entries[..shown] {
            output.push(self.format_value(c, entry, recurse_times, false)?);
        }
        self.indentation -= ENTRY_INDENTATION;
        if weak && matches!(self.options.sorted, Sorted::No) {
            output.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
        }
        push_remaining(&mut output, entries.len() - shown);
        Ok(output)
    }

    /// `formatMapIterInner`: entries alternate keys and values.
    pub(super) fn format_map_entries(
        &mut self,
        c: &mut Context<'_>,
        entries: &[RootId],
        recurse_times: usize,
        weak: bool,
    ) -> Result<Vec<String>, RootedError> {
        let pairs = entries.len() / KEY_VALUE_WIDTH;
        let shown = self.shown(pairs);
        self.indentation += ENTRY_INDENTATION;
        let mut output = Vec::with_capacity(shown + 1);
        for [key, entry] in entries.as_chunks::<KEY_VALUE_WIDTH>().0.iter().take(shown) {
            let key = self.format_value(c, *key, recurse_times, false)?;
            let entry = self.format_value(c, *entry, recurse_times, false)?;
            output.push(if weak {
                format!("{key} => {entry}")
            } else {
                let braces = ("[".to_owned(), "]".to_owned());
                self.reduce_to_single_string(
                    vec![key, entry],
                    "",
                    &braces,
                    Extras::Array,
                    recurse_times,
                    None,
                )
            });
        }
        self.indentation -= ENTRY_INDENTATION;
        if weak && matches!(self.options.sorted, Sorted::No) {
            output.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
        }
        push_remaining(&mut output, pairs - shown);
        Ok(output)
    }

    /// `formatArray`.
    pub(super) fn format_array(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
    ) -> Result<Vec<String>, RootedError> {
        let length = array_length(c, value)?;
        let shown = self.shown(length);
        let mut output = Vec::with_capacity(shown + 1);
        for index in 0..shown {
            let key = c.string_rooted(&index.to_string());
            if c.own_property_fields_rooted(value, key)?.is_none() {
                return self.format_sparse_array(
                    c,
                    value,
                    recurse_times,
                    shown,
                    output,
                    index,
                    length,
                );
            }
            output.push(self.format_property(c, value, recurse_times, key, Extras::Element)?);
        }
        push_remaining(&mut output, length - shown);
        Ok(output)
    }

    /// `formatSpecialArray`: holes become `<n empty items>`.
    pub(super) fn format_sparse_array(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
        max_length: usize,
        mut output: Vec<String>,
        start: usize,
        length: usize,
    ) -> Result<Vec<String>, RootedError> {
        let keys = c.enumerable_own_keys_rooted(value, false, true)?;
        let index = self.push_sparse_entries(
            c,
            value,
            recurse_times,
            &keys,
            max_length,
            start,
            &mut output,
        )?;
        let remaining = length - index;
        if output.len() != max_length {
            if remaining > 0 {
                self.push_empty_items(c, &mut output, remaining)?;
            }
        } else {
            push_remaining(&mut output, remaining);
        }
        Ok(output)
    }

    /// The present elements of a sparse array from `start` on, each after the run of holes
    /// before it, while `output` has room. Returns the index the walk reached.
    fn push_sparse_entries(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
        keys: &[RootId],
        max_length: usize,
        start: usize,
        output: &mut Vec<String>,
    ) -> Result<usize, RootedError> {
        let mut index = start;
        let mut position = start;
        while position < keys.len() && output.len() < max_length {
            let key = keys[position];
            let text = c.string_text(key)?.unwrap_or_default();
            let Some(number) = array_index(&text) else {
                break;
            };
            if number > MAX_ARRAY_INDEX {
                break;
            }
            let number = number as usize;
            if number != index {
                self.push_empty_items(c, output, number - index)?;
                index = number;
                if output.len() == max_length {
                    break;
                }
            }
            output.push(self.format_property(c, value, recurse_times, key, Extras::Element)?);
            index += 1;
            position += 1;
        }
        Ok(index)
    }

    /// A run of `count` holes, written `<count empty items>`.
    fn push_empty_items(
        &self,
        c: &mut Context<'_>,
        output: &mut Vec<String>,
        count: usize,
    ) -> Result<(), RootedError> {
        let text = format!("<{count} empty item{}>", plural(count));
        output.push(self.stylize(c, &text, "undefined")?);
        Ok(())
    }

    /// `formatTypedArray`.
    pub(super) fn format_typed_array(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        length: usize,
        recurse_times: usize,
    ) -> Result<Vec<String>, RootedError> {
        let shown = self.shown(length);
        let mut output = Vec::with_capacity(shown + 1);
        for index in 0..shown {
            let element = get(c, value, &index.to_string())?;
            let (text, style) = primitive_text(c, element, self.options.numeric_separator)?;
            output.push(self.stylize(c, &text, style)?);
        }
        push_remaining(&mut output, length - shown);
        if self.options.show_hidden {
            self.indentation += ENTRY_INDENTATION;
            for name in [
                "BYTES_PER_ELEMENT",
                "length",
                "byteLength",
                "byteOffset",
                "buffer",
            ] {
                let property = get(c, value, name)?;
                let text = self.format_value(c, property, recurse_times, true)?;
                output.push(format!("[{name}]: {text}"));
            }
            self.indentation -= ENTRY_INDENTATION;
        }
        Ok(output)
    }
}

/// `array.length` as a count.
pub(super) fn array_length(c: &mut Context<'_>, value: RootId) -> Result<usize, RootedError> {
    let length = get(c, value, "length")?;
    Ok(number_option(c, length).unwrap_or_default().max(0.0) as usize)
}

/// Whether the first `count` elements are numbers or bigints (`groupArrayElements`' order).
pub(super) fn all_numeric(
    c: &mut Context<'_>,
    value: RootId,
    count: usize,
) -> Result<bool, RootedError> {
    for index in 0..count {
        let element = get(c, value, &index.to_string())?;
        if !matches!(type_of(c, element), ValueType::Number | ValueType::BigInt) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `numberRegExp`: a canonical array index.
pub(super) fn array_index(text: &str) -> Option<f64> {
    let canonical = text == "0"
        || (!text.starts_with('0')
            && !text.is_empty()
            && text.bytes().all(|byte| byte.is_ascii_digit()));
    canonical.then(|| text.parse().ok()).flatten()
}
