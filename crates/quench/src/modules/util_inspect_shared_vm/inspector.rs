//! The traversal state of one `inspect` call (`ctx`) and `formatValue`: proxies, custom
//! inspectors, circular references, and the body every shape shares (`formatRaw`).

use super::bases::prefix;
use super::constructor::is_prototype_object;
use super::entries::all_numeric;
use super::options::{Compact, Options, Sorted, Stylize};
use super::primitives::stylize_with_color;
use super::shape::{
    classify_iterable, classify_plain, Body, Opened, Probe, ITERABLE_OPENS, PLAIN_OPENS,
};
use super::text::{js_length, remove_colors};
use super::*;
use crate::modules::console_shared_vm::ENTRY_INDENTATION;

/// `formatRaw`: output past this many units at one indentation stops further recursion.
const OUTPUT_BUDGET: usize = 1 << 27;
/// `formatValue`'s text for a revoked proxy.
const REVOKED_PROXY: &str = "<Revoked Proxy>";

/// What a formatted entry is (`kObjectType`, `kArrayType`, `kArrayExtrasType`): an object's
/// property, an array element, which carries no key, or an array's other property. A
/// container's extras type is `Object` or `Array`.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Extras {
    Object,
    Element,
    Array,
}

/// The traversal state of one `inspect` call (`ctx`).
pub(super) struct Inspector {
    pub(super) options: Options,
    pub(super) seen: Vec<RootId>,
    pub(super) circular: Vec<RootId>,
    pub(super) indentation: usize,
    pub(super) current_depth: usize,
    /// The output charged at each indentation level (`indentation / ENTRY_INDENTATION`).
    pub(super) budget: Vec<usize>,
}

/// A container's formatter: what `formatRaw` writes before the object's own keys.
pub(super) enum Formatter {
    None,
    Array,
    TypedArray { length: usize },
    Set(Vec<RootId>),
    Map(Vec<(RootId, RootId)>),
    Iterator,
    ArrayBuffer,
    Promise,
    WeakCollection { map: bool },
}

/// What `formatValue` shows for a proxy: the value at its innermost target, or text in its place.
enum ProxyView {
    Value(RootId),
    Text(String),
}

/// `inspect(value, options)` with prepared options.
pub(crate) fn inspect_value(
    c: &mut Context<'_>,
    value: RootId,
    options: Options,
) -> Result<String, RootedError> {
    let mut inspector = Inspector {
        options,
        seen: Vec::new(),
        circular: Vec::new(),
        indentation: 0,
        current_depth: 0,
        budget: Vec::new(),
    };
    inspector.format_value(c, value, 0, false)
}

impl Inspector {
    pub(super) fn stylize(
        &self,
        c: &mut Context<'_>,
        text: &str,
        style: &str,
    ) -> Result<String, RootedError> {
        match self.options.stylize {
            Stylize::Plain => Ok(text.to_owned()),
            Stylize::Colors => stylize_with_color(c, text, style),
            Stylize::User(function) => {
                let text = c.string_rooted(text);
                let style = c.string_rooted(style);
                let undefined = c.undefined();
                let result = c.call_rooted(function, undefined, &[text, style])?;
                c.to_string(result)
            }
        }
    }

    pub(super) fn visible_length(&self, text: &str) -> usize {
        if self.options.colors {
            js_length(&remove_colors(text))
        } else {
            js_length(text)
        }
    }

    /// `formatValue`: primitives print at once; a proxy shows its target; a custom inspector
    /// may print the value itself; anything else is formatted unless it is already being formatted.
    pub(super) fn format_value(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
        typed_array: bool,
    ) -> Result<String, RootedError> {
        match type_of(c, value) {
            ValueType::Object | ValueType::Function => {}
            ValueType::Null => return self.stylize(c, "null", "null"),
            _ => return self.format_primitive(c, value),
        }
        let context = value;
        let value = match c.proxy_details_rooted(value)? {
            Some((target, handler)) => match self.proxy_view(c, target, handler, recurse_times)? {
                ProxyView::Text(text) => return Ok(text),
                ProxyView::Value(target) => target,
            },
            None => value,
        };
        if self.options.custom_inspect {
            if let Some(text) = self.custom_inspected(c, context, value, recurse_times)? {
                return Ok(text);
            }
        }
        self.format_seen_or_raw(c, value, recurse_times, typed_array)
    }

    /// `formatValue`'s proxy step: a revoked proxy or `showProxy` writes text, otherwise the
    /// value is the innermost target.
    fn proxy_view(
        &mut self,
        c: &mut Context<'_>,
        target: RootId,
        handler: RootId,
        recurse_times: usize,
    ) -> Result<ProxyView, RootedError> {
        if type_of(c, target) == ValueType::Null {
            return Ok(ProxyView::Text(self.stylize(
                c,
                REVOKED_PROXY,
                "special",
            )?));
        }
        if self.options.show_proxy {
            return Ok(ProxyView::Text(self.format_proxy(
                c,
                target,
                handler,
                recurse_times,
            )?));
        }
        let mut value = target;
        while let Some((inner, _)) = c.proxy_details_rooted(value)? {
            if type_of(c, inner) == ValueType::Null {
                return Ok(ProxyView::Text(self.stylize(
                    c,
                    REVOKED_PROXY,
                    "special",
                )?));
            }
            value = inner;
        }
        Ok(ProxyView::Value(value))
    }

    /// `formatValue`'s custom inspector: the text a `[util.inspect.custom]` method returns.
    /// `None` when there is no such method or it returns the value itself.
    fn custom_inspected(
        &mut self,
        c: &mut Context<'_>,
        context: RootId,
        value: RootId,
        recurse_times: usize,
    ) -> Result<Option<String>, RootedError> {
        let custom_key = primordial(c, "custom")?;
        let custom = c.get_property_rooted(value, custom_key)?;
        let inspect = primordial(c, "inspect")?;
        if !c.is_callable_rooted(custom)?
            || c.strict_equal_rooted(custom, inspect)?
            || is_prototype_object(c, value)?
        {
            return Ok(None);
        }
        let depth = match self.options.depth {
            Some(depth) => c.number(depth - recurse_times as f64),
            None => c.null(),
        };
        let options = self.options.user_object(c)?;
        let result = c.call_rooted(custom, context, &[depth, options, inspect])?;
        if c.strict_equal_rooted(result, context)? {
            return Ok(None);
        }
        let Some(text) = c.string_text(result)? else {
            return self.format_value(c, result, recurse_times, false).map(Some);
        };
        Ok(Some(text.replace(
            '\n',
            &format!("\n{}", " ".repeat(self.indentation)),
        )))
    }

    /// A value already being formatted is `[Circular *n]`; anything else is `formatRaw`.
    fn format_seen_or_raw(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
        typed_array: bool,
    ) -> Result<String, RootedError> {
        for seen in self.seen.clone() {
            if c.strict_equal_rooted(seen, value)? {
                let index = match self.circular_index(c, value)? {
                    Some(index) => index,
                    None => {
                        self.circular.push(value);
                        self.circular.len()
                    }
                };
                return self.stylize(c, &format!("[Circular *{index}]"), "special");
            }
        }
        self.format_raw(c, value, recurse_times, typed_array)
    }

    fn circular_index(
        &self,
        c: &mut Context<'_>,
        value: RootId,
    ) -> Result<Option<usize>, RootedError> {
        for (index, entry) in self.circular.iter().enumerate() {
            if c.strict_equal_rooted(*entry, value)? {
                return Ok(Some(index + 1));
            }
        }
        Ok(None)
    }

    fn format_proxy(
        &mut self,
        c: &mut Context<'_>,
        target: RootId,
        handler: RootId,
        recurse_times: usize,
    ) -> Result<String, RootedError> {
        if self.options.depth_exceeded(recurse_times) {
            return self.stylize(c, "Proxy [Array]", "special");
        }
        let recurse_times = recurse_times + 1;
        self.indentation += ENTRY_INDENTATION;
        let output = vec![
            self.format_value(c, target, recurse_times, false)?,
            self.format_value(c, handler, recurse_times, false)?,
        ];
        self.indentation -= ENTRY_INDENTATION;
        let braces = ("Proxy [".to_owned(), "]".to_owned());
        Ok(self.reduce_to_single_string(output, "", &braces, Extras::Array, recurse_times, None))
    }

    /// `formatRaw`: the value's header and opening, then its body.
    fn format_raw(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
        typed_array: bool,
    ) -> Result<String, RootedError> {
        let mut proto_props = (self.options.show_hidden
            && !self.options.depth_exceeded(recurse_times))
        .then(Vec::new);
        let constructor = self.constructor_name(c, value, recurse_times, &mut proto_props)?;
        let proto_props = proto_props.filter(|props| !props.is_empty());
        let tag = self.shown_tag(c, value)?;
        let probe = Probe {
            value,
            recurse_times,
            typed_array,
            constructor: constructor.as_deref(),
            tag: &tag,
            has_proto_props: proto_props.is_some(),
        };
        let opened = match classify_iterable(c, value, probe.constructor)? {
            Some(shape) => ITERABLE_OPENS[shape as usize](self, c, &probe, shape)?,
            None => {
                let keys = self.keys(c, value)?;
                let shape = classify_plain(c, value, probe.constructor)?;
                PLAIN_OPENS[shape as usize](self, c, &probe, shape, keys)?
            }
        };
        match opened {
            Opened::Done(text) => Ok(text),
            Opened::Body(body) => self.format_body(c, &probe, body, proto_props),
        }
    }

    /// The value's `Symbol.toStringTag` as `formatRaw` prints it: empty where absent, or where
    /// the property itself is printed (enumerable, or any with `showHidden`).
    fn shown_tag(&self, c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
        let tag_key = primordial(c, "toStringTag")?;
        let tag_value = c.get_property_rooted(value, tag_key)?;
        let mut tag = c.string_text(tag_value)?.unwrap_or_default();
        if !tag.is_empty() {
            let shown_twice = match c.own_property_fields_rooted(value, tag_key)? {
                Some(fields) => self.options.show_hidden || fields.enumerable == Some(true),
                None => false,
            };
            if shown_twice {
                tag.clear();
            }
        }
        Ok(tag)
    }

    /// The part of `formatRaw` every shape shares: the depth cut, the entries and properties,
    /// the circular reference marker, sorting and the reduction to one string.
    fn format_body(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        body: Body,
        proto_props: Option<Vec<String>>,
    ) -> Result<String, RootedError> {
        if self.options.depth_exceeded(probe.recurse_times) {
            return self.depth_cut(c, probe);
        }
        let Body {
            mut base,
            formatter,
            mut braces,
            extras,
            keys,
        } = body;
        let (value, recurse_times) = (probe.value, probe.recurse_times + 1);
        self.seen.push(value);
        self.current_depth = recurse_times;
        let mut output = self.format_entries(c, value, recurse_times, &formatter, &mut braces)?;
        for &key in &keys {
            output.push(self.format_property(c, value, recurse_times, key, extras)?);
        }
        output.extend(proto_props.into_iter().flatten());
        self.mark_circular(c, value, &mut base, &mut braces)?;
        self.seen.pop();
        self.sort_properties(c, &mut output, extras, keys.len())?;
        let numeric = array_numeric(c, &formatter, value, output.len())?;
        let result =
            self.reduce_to_single_string(output, &base, &braces, extras, recurse_times, numeric);
        self.charge_output(&result);
        Ok(result)
    }

    /// `formatRaw`'s depth cut: the value's name in brackets, without its entries.
    fn depth_cut(&self, c: &mut Context<'_>, probe: &Probe<'_>) -> Result<String, RootedError> {
        let name = prefix(probe.constructor, probe.tag, "Object", "");
        let name = &name[..name.len() - 1];
        let name = if probe.constructor.is_some() {
            format!("[{name}]")
        } else {
            name.to_owned()
        };
        self.stylize(c, &name, "special")
    }

    /// Charges a formatted value's length to the budget of its indentation; past
    /// `OUTPUT_BUDGET`, the containers still to come are cut to their names.
    fn charge_output(&mut self, result: &str) {
        let level = self.indentation / ENTRY_INDENTATION;
        if level >= self.budget.len() {
            self.budget.resize(level + 1, 0);
        }
        self.budget[level] += js_length(result);
        if self.budget[level] > OUTPUT_BUDGET {
            self.options.depth = Some(-1.0);
        }
    }

    /// `<ref *N>` before the base text, or before the opening brace on a single line, where
    /// the value is referenced from inside itself.
    fn mark_circular(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        base: &mut String,
        braces: &mut (String, String),
    ) -> Result<(), RootedError> {
        if let Some(index) = self.circular_index(c, value)? {
            let reference = self.stylize(c, &format!("<ref *{index}>"), "special")?;
            if self.options.compact != Compact::Single {
                *base = if base.is_empty() {
                    reference
                } else {
                    format!("{reference} {base}")
                };
            } else {
                braces.0 = format!("{reference} {}", braces.0);
            }
        }
        Ok(())
    }

    /// `sorted`: all of an object's entries, or the `keys` properties after an array's or
    /// collection's elements.
    fn sort_properties(
        &self,
        c: &mut Context<'_>,
        output: &mut Vec<String>,
        extras: Extras,
        keys: usize,
    ) -> Result<(), RootedError> {
        if matches!(self.options.sorted, Sorted::No) {
            return Ok(());
        }
        if extras == Extras::Object {
            sort_output(c, output, self.options.sorted)?;
        } else if keys > 1 {
            let mut tail = output.split_off(output.len() - keys);
            sort_output(c, &mut tail, self.options.sorted)?;
            output.append(&mut tail);
        }
        Ok(())
    }

    /// `getKeys`: own enumerable keys and symbols, or every own key with `showHidden`.
    pub(super) fn keys(
        &self,
        c: &mut Context<'_>,
        value: RootId,
    ) -> Result<Vec<RootId>, RootedError> {
        if self.options.show_hidden {
            c.own_keys_rooted(value)
        } else {
            c.enumerable_own_keys_rooted(value, true, true)
        }
    }
}

/// Whether an array-like formatter's first `count` elements are all numbers; `None` for other
/// shapes.
fn array_numeric(
    c: &mut Context<'_>,
    formatter: &Formatter,
    value: RootId,
    count: usize,
) -> Result<Option<bool>, RootedError> {
    match formatter {
        Formatter::Array | Formatter::TypedArray { .. } => Ok(Some(all_numeric(c, value, count)?)),
        Formatter::None
        | Formatter::Set(..)
        | Formatter::Map(..)
        | Formatter::Iterator
        | Formatter::ArrayBuffer
        | Formatter::Promise
        | Formatter::WeakCollection { .. } => Ok(None),
    }
}

/// Sorts entries by UTF-16 code units, or by the caller's comparator.
fn sort_output(
    c: &mut Context<'_>,
    output: &mut [String],
    sorted: Sorted,
) -> Result<(), RootedError> {
    let Sorted::By(comparator) = sorted else {
        output.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
        return Ok(());
    };
    for index in 1..output.len() {
        let mut position = index;
        while position > 0 {
            let left = c.string_rooted(&output[position - 1]);
            let right = c.string_rooted(&output[position]);
            let undefined = c.undefined();
            let order = c.call_rooted(comparator, undefined, &[left, right])?;
            if c.to_number(order)? > 0.0 {
                output.swap(position - 1, position);
                position -= 1;
            } else {
                break;
            }
        }
    }
    Ok(())
}
