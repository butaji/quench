//! Property entries: `formatProperty` with its descriptor, value, getter and setter cases, and
//! the key spelling `keyStrRegExp` decides.

use super::*;
use super::options::{Compact, Getters};
use super::text::{escape_units, quote};
use crate::modules::console_shared_vm::ENTRY_INDENTATION;
use quench_runtime::DescriptorFields;

/// `formatProperty`: a value's property indents by three columns in `compact: true` mode.
const SINGLE_LINE_PROPERTY_INDENTATION: usize = 3;

impl Inspector {
    /// `formatProperty`.
    pub(super) fn format_property(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        recurse_times: usize,
        key: RootId,
        extras: Extras,
    ) -> Result<String, RootedError> {
        let fields = match c.own_property_fields_rooted(value, key)? {
            Some(fields) => fields,
            None => {
                let value = c.get_property_rooted(value, key)?;
                DescriptorFields {
                    value: Some(value),
                    enumerable: Some(false),
                    ..DescriptorFields::default()
                }
            }
        };
        self.format_described(c, recurse_times, key, extras, fields, value)
    }

    /// `formatProperty` with the property's descriptor; getters run on `receiver`.
    pub(super) fn format_described(
        &mut self,
        c: &mut Context<'_>,
        recurse_times: usize,
        key: RootId,
        extras: Extras,
        fields: DescriptorFields,
        receiver: RootId,
    ) -> Result<String, RootedError> {
        let (text, separator) = match defined(c, fields.value) {
            Some(property) => self.property_value_text(c, recurse_times, extras, property)?,
            None => (
                self.accessor_text(c, recurse_times, receiver, &fields)?,
                " ".to_owned(),
            ),
        };
        if extras == Extras::Element {
            return Ok(text);
        }
        let name = self.property_name(c, key, fields.enumerable)?;
        Ok(format!("{name}:{separator}{text}"))
    }

    /// `formatProperty`'s value case, indented; a long single-line property breaks onto its
    /// own line, and the separator says where.
    fn property_value_text(
        &mut self,
        c: &mut Context<'_>,
        recurse_times: usize,
        extras: Extras,
        property: RootId,
    ) -> Result<(String, String), RootedError> {
        let indentation = if self.options.compact != Compact::Single || extras != Extras::Object {
            ENTRY_INDENTATION
        } else {
            SINGLE_LINE_PROPERTY_INDENTATION
        };
        self.indentation += indentation;
        let text = self.format_value(c, property, recurse_times, false)?;
        let mut separator = " ".to_owned();
        if indentation == SINGLE_LINE_PROPERTY_INDENTATION
            && self.options.break_length < self.visible_length(&text) as f64
        {
            separator = format!("\n{}", " ".repeat(self.indentation));
        }
        self.indentation -= indentation;
        Ok((text, separator))
    }

    /// `formatProperty`'s accessor cases: `[Getter]`, `[Setter]`, or what the getter returns
    /// when `getters` asks for it.
    fn accessor_text(
        &mut self,
        c: &mut Context<'_>,
        recurse_times: usize,
        receiver: RootId,
        fields: &DescriptorFields,
    ) -> Result<String, RootedError> {
        if let Some(getter) = defined(c, fields.get) {
            let setter = defined(c, fields.set);
            let label = if setter.is_some() {
                "Getter/Setter"
            } else {
                "Getter"
            };
            if self.invokes_getter(setter.is_some()) {
                self.format_getter(c, getter, receiver, label, recurse_times)
            } else {
                self.stylize(c, &format!("[{label}]"), "special")
            }
        } else if defined(c, fields.set).is_some() {
            self.stylize(c, "[Setter]", "special")
        } else {
            self.stylize(c, "undefined", "undefined")
        }
    }

    /// Whether `getters` runs an accessor's getter, given whether the property has a setter.
    fn invokes_getter(&self, has_setter: bool) -> bool {
        match self.options.getters {
            Getters::No => false,
            Getters::All => true,
            Getters::Get => !has_setter,
            Getters::Set => has_setter,
        }
    }

    /// The key as `formatProperty` writes it: a symbol in brackets, `['__proto__']`, a
    /// non-enumerable key in brackets, an identifier bare, anything else quoted.
    fn property_name(
        &mut self,
        c: &mut Context<'_>,
        key: RootId,
        enumerable: Option<bool>,
    ) -> Result<String, RootedError> {
        if c.is_symbol_rooted(key)? {
            let symbol = call_primordial(c, "symbolToString", key, &[])?;
            let units = c.string_code_units(symbol)?.unwrap_or_default();
            let escaped = String::from_utf16_lossy(&escape_units(&units, true));
            return Ok(format!("[{}]", self.stylize(c, &escaped, "symbol")?));
        }
        let units = c.string_code_units(key)?.unwrap_or_default();
        let text = String::from_utf16_lossy(&units);
        if text == "__proto__" {
            Ok("['__proto__']".to_owned())
        } else if enumerable == Some(false) {
            Ok(format!(
                "[{}]",
                String::from_utf16_lossy(&escape_units(&units, true))
            ))
        } else if identifier_key(&text) {
            self.stylize(c, &text, "name")
        } else {
            self.stylize(c, &quote(&units), "string")
        }
    }

    fn format_getter(
        &mut self,
        c: &mut Context<'_>,
        getter: RootId,
        receiver: RootId,
        label: &str,
        recurse_times: usize,
    ) -> Result<String, RootedError> {
        let open = self.stylize(c, &format!("[{label}:"), "special")?;
        let close = self.stylize(c, "]", "special")?;
        let result = match c.call_rooted(getter, receiver, &[]) {
            Ok(result) => result,
            Err(error) => {
                let Some(exception) = error.exception else {
                    return Err(error);
                };
                let message = get(c, exception, "message")?;
                let message = c.to_string(message)?;
                return Ok(format!("{open} <Inspection threw ({message})>{close}"));
            }
        };
        self.indentation += ENTRY_INDENTATION;
        let text = match type_of(c, result) {
            ValueType::Null => format!("{open} {}{close}", self.stylize(c, "null", "null")?),
            ValueType::Object => {
                let label = self.stylize(c, &format!("[{label}]"), "special")?;
                format!(
                    "{label} {}",
                    self.format_value(c, result, recurse_times, false)?
                )
            }
            _ => format!("{open} {}{close}", self.format_primitive(c, result)?),
        };
        self.indentation -= ENTRY_INDENTATION;
        Ok(text)
    }
}

/// The slot's value when it is defined (not `undefined`).
fn defined(c: &Context<'_>, root: Option<RootId>) -> Option<RootId> {
    root.filter(|root| type_of(c, *root) != ValueType::Undefined)
}

/// `keyStrRegExp`: a key `formatProperty` writes unquoted.
pub(in crate::modules) fn identifier_key(key: &str) -> bool {
    let mut characters = key.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}
