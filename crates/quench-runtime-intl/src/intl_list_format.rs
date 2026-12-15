use crate::intl_prelude::*;
use crate::option_read::get_option;
use quench_intl::LocaleMatcher;
use quench_temporal::{OptionEnum, option_enum};

option_enum! {
    /// The `type` option: how the items are joined.
    pub(crate) enum ListType {
        Conjunction = ["conjunction"],
        Disjunction = ["disjunction"],
        Unit = ["unit"],
    }
}

option_enum! {
    /// The `style` option: the full, short or narrow joining words.
    pub(crate) enum ListStyle {
        Long = ["long"],
        Short = ["short"],
        Narrow = ["narrow"],
    }
}

const LIST_FORMAT_LOCALE_SLOT: &str = "\0quench:intl-list-format-locale";
const LIST_FORMAT_TYPE_SLOT: &str = "\0quench:intl-list-format-type";
const LIST_FORMAT_STYLE_SLOT: &str = "\0quench:intl-list-format-style";
const LIST_PAIR_LENGTH: usize = 2;

struct ListPart {
    kind: &'static str,
    value: JsString,
}

#[quench_macros::ext(IntlListFormatVm)]
impl Vm {
    pub(super) fn install_intl_list_format_for_realm(
        &mut self,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(Native::IntlListFormat, global, global);
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm
            .intrinsics
            .intl_list_format_constructors
            .insert(global, constructor);
        self.realm
            .intrinsics
            .intl_list_format_prototypes
            .insert(global, prototype);
        self.set_builtin_function_name(constructor, "ListFormat")?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes::FROZEN,
        );
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_builtin_to_string_tag(prototype, "Intl.ListFormat")?;
        self.install_list_format_methods(global, prototype, constructor)?;
        self.set_builtin_value_named(intl, "ListFormat", constructor)
    }

    fn install_list_format_methods(
        &mut self,
        global: Value,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        let format = self.native_with_realm(Native::IntlListFormatFormat, global, global);
        self.set_builtin_function_name(format, "format")?;
        self.set_builtin_value_named(prototype, "format", format)?;
        let format_to_parts =
            self.native_with_realm(Native::IntlListFormatFormatToParts, global, global);
        self.set_builtin_function_name(format_to_parts, "formatToParts")?;
        self.set_builtin_value_named(prototype, "formatToParts", format_to_parts)?;
        let resolved_options =
            self.native_with_realm(Native::IntlListFormatResolvedOptions, global, global);
        self.set_builtin_function_name(resolved_options, "resolvedOptions")?;
        self.set_builtin_value_named(prototype, "resolvedOptions", resolved_options)?;
        let supported =
            self.native_with_realm(Native::IntlListFormatSupportedLocalesOf, global, global);
        self.set_builtin_function_name(supported, "supportedLocalesOf")?;
        self.set_builtin_value_named(constructor, "supportedLocalesOf", supported)
    }

    pub(super) fn intl_list_format_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |vm| {
            let prototype = vm.intl_instance_prototype(p, new_target, Native::IntlListFormat)?;
            vm.with_call_roots([prototype], |vm| {
                let locales = vm.canonical_locale_list(p, args.first().copied())?;
                let locale = locales.first().cloned().unwrap_or_else(|| "en-US".into());
                let (style, kind) = vm.list_format_options(p, args.get(1).copied())?;

                let instance = vm.allocate_object(Self::empty_object(prototype));
                vm.set_hidden_string(instance, LIST_FORMAT_LOCALE_SLOT, &locale)?;
                vm.set_hidden_string(instance, LIST_FORMAT_STYLE_SLOT, style.name())?;
                vm.set_hidden_string(instance, LIST_FORMAT_TYPE_SLOT, kind.name())?;
                Ok(instance)
            })
        })
    }

    fn list_format_options(
        &mut self,
        p: &ResidualProgram,
        options: Option<Value>,
    ) -> Result<(ListStyle, ListType), JsError> {
        let options = self.get_options_object(p, options)?;
        get_option::<LocaleMatcher>(self, p, options, "localeMatcher")?;
        let kind = get_option(self, p, options, "type")?.unwrap_or(ListType::Conjunction);
        let style = get_option(self, p, options, "style")?.unwrap_or(ListStyle::Long);
        Ok((style, kind))
    }

    pub(super) fn intl_list_format_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native == Native::IntlListFormatSupportedLocalesOf {
            return self.intl_supported_locales_of(
                p,
                args,
                crate::intl_number::is_supported_locale,
            );
        }
        if native == Native::IntlListFormatResolvedOptions {
            return self.list_format_resolved_options(p, this);
        }
        self.list_format_slot(p, this, LIST_FORMAT_LOCALE_SLOT)?;
        let parts = self.list_format_parts(p, this, args.first().copied())?;
        if native == Native::IntlListFormatFormat {
            let text = parts
                .iter()
                .flat_map(|part| part.value.units().iter())
                .collect::<Vec<_>>();
            return Ok(self.allocate_string(JsString::from_units(&text)));
        }
        self.list_format_parts_array(parts)
    }

    fn list_format_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let locale = self.list_format_slot(p, this, LIST_FORMAT_LOCALE_SLOT)?;
        let kind = list_format_option::<ListType>(self, p, this, LIST_FORMAT_TYPE_SLOT)?;
        let style = list_format_option::<ListStyle>(self, p, this, LIST_FORMAT_STYLE_SLOT)?;
        let result = self.object();
        self.set_intl_string_property(result, "locale", &locale)?;
        self.set_intl_string_property(result, "type", kind.name())?;
        self.set_intl_string_property(result, "style", style.name())?;
        Ok(result)
    }

    fn list_format_parts_array(&mut self, parts: Vec<ListPart>) -> Result<Value, JsError> {
        let mut values = Vec::with_capacity(parts.len());
        for part in parts {
            let object = self.allocate_object(Self::empty_object(
                self.realm_object_prototype(self.realm.globals),
            ));
            self.set_intl_string_property(object, "type", part.kind)?;
            let atom = self.atom.runtime.value;
            let value = self.allocate_string(part.value);
            self.set_property(object, atom, value)?;
            values.push(object);
        }
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        Ok(self.allocate_array_of(prototype, &values))
    }

    fn list_format_parts(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
        value: Option<Value>,
    ) -> Result<Vec<ListPart>, JsError> {
        let value = value.unwrap_or(Value::UNDEFINED);
        self.with_call_roots([formatter, value], |vm| {
            let mut items = Vec::new();
            if !value.is_undefined() {
                let iterator = vm.get_iterator(p, value)?;
                let iterator = vm.iterator_get_direct(p, iterator)?;
                vm.with_call_roots([iterator], |vm| {
                    while let Some(item) = vm.iterator_step_value(p, iterator)? {
                        let Some(item) = vm.heap_reads().string(item) else {
                            let error = vm
                                .type_error(p, "ListFormat iterable values must be strings".into());
                            return Err(vm.iterator_abrupt(p, iterator, error));
                        };
                        items.push(item);
                    }
                    Ok(())
                })?;
            }
            let kind = list_format_option::<ListType>(vm, p, formatter, LIST_FORMAT_TYPE_SLOT)?;
            let style = list_format_option::<ListStyle>(vm, p, formatter, LIST_FORMAT_STYLE_SLOT)?;
            let locale = vm.list_format_slot(p, formatter, LIST_FORMAT_LOCALE_SLOT)?;
            Ok(join_list_parts(&items, &locale, &kind, &style))
        })
    }

    fn list_format_slot(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        slot: &str,
    ) -> Result<String, JsError> {
        self.hidden_string(object, slot)
            .ok_or_else(|| self.type_error(p, "not a ListFormat object".into()))
    }
}

/// The option variant a ListFormat slot stores, or a TypeError when the object has no such slot.
fn list_format_option<T: OptionEnum>(
    vm: &mut Vm,
    p: &ResidualProgram,
    object: Value,
    slot: &str,
) -> Result<T, JsError> {
    crate::intl_number::hidden_option(vm, object, slot)
        .ok_or_else(|| vm.type_error(p, "not a ListFormat object".into()))
}

fn join_list_parts(
    items: &[JsString],
    locale: &str,
    kind: ListType,
    style: ListStyle,
) -> Vec<ListPart> {
    let mut parts = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            let separator = list_separator(index, items.len(), locale, kind, style);
            parts.push(ListPart {
                kind: "literal",
                value: separator.into(),
            });
        }
        parts.push(ListPart {
            kind: "element",
            value: item.clone(),
        });
    }
    parts
}

pub(crate) fn list_separator(
    index: usize,
    length: usize,
    locale: &str,
    kind: ListType,
    style: ListStyle,
) -> &'static str {
    if style == ListStyle::Narrow {
        return narrow_list_separator(kind);
    }
    let spanish = locale.starts_with("es");
    if kind == ListType::Unit && !spanish {
        return ", ";
    }
    let word = list_word(kind, style, spanish);
    if length == LIST_PAIR_LENGTH {
        return word;
    }
    if index + 1 != length {
        return ", ";
    }
    final_list_separator(kind, style, spanish, word)
}

fn narrow_list_separator(kind: ListType) -> &'static str {
    if kind == ListType::Unit { " " } else { ", " }
}

fn list_word(kind: ListType, style: ListStyle, spanish: bool) -> &'static str {
    if style == ListStyle::Short && !spanish && kind == ListType::Conjunction {
        " & "
    } else if kind == ListType::Disjunction {
        if spanish { " o " } else { " or " }
    } else if spanish {
        " y "
    } else {
        " and "
    }
}

fn final_list_separator(
    kind: ListType,
    style: ListStyle,
    spanish: bool,
    word: &'static str,
) -> &'static str {
    if kind == ListType::Unit && spanish && style == ListStyle::Short {
        return ", ";
    }
    if spanish {
        word
    } else if style == ListStyle::Short {
        if kind == ListType::Disjunction {
            ", or "
        } else {
            ", & "
        }
    } else {
        match (kind, style) {
            (ListType::Disjunction, ListStyle::Short) => ", or ",
            (ListType::Conjunction | ListType::Unit, ListStyle::Short) => ", & ",
            (ListType::Disjunction, ListStyle::Long | ListStyle::Narrow) => ", or ",
            (ListType::Conjunction | ListType::Unit, ListStyle::Long | ListStyle::Narrow) => {
                ", and "
            }
        }
    }
}
