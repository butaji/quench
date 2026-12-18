use crate::intl_namespace::OptionValue;
use crate::intl_number::{intl_slot_option, intl_slot_string};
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
        let constructor = self.native_in(Native::IntlListFormat, global, Some(global));
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::ListFormatConstructor,
            constructor,
        );
        self.realm
            .intrinsics
            .set_intl(global, IntlIntrinsic::ListFormatPrototype, prototype);
        self.set_builtin_function_name(constructor, quench_runtime::static_atom!("ListFormat"))?;
        self.link_frozen_constructor(constructor, prototype)?;
        self.install_builtin_to_string_tag(prototype, "Intl.ListFormat")?;
        self.install_list_format_methods(global, prototype, constructor)?;
        self.set_builtin_value_named(intl, quench_runtime::static_atom!("ListFormat"), constructor)
    }

    fn install_list_format_methods(
        &mut self,
        global: Value,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        let format = self.native_in(Native::IntlListFormatFormat, global, Some(global));
        self.set_builtin_function_name(format, quench_runtime::static_atom!("format"))?;
        self.set_builtin_value_named(prototype, quench_runtime::static_atom!("format"), format)?;
        let format_to_parts =
            self.native_in(Native::IntlListFormatFormatToParts, global, Some(global));
        self.set_builtin_function_name(format_to_parts, quench_runtime::static_atom!("formatToParts"))?;
        self.set_builtin_value_named(prototype, quench_runtime::static_atom!("formatToParts"), format_to_parts)?;
        let resolved_options =
            self.native_in(Native::IntlListFormatResolvedOptions, global, Some(global));
        self.set_builtin_function_name(resolved_options, quench_runtime::static_atom!("resolvedOptions"))?;
        self.set_builtin_value_named(prototype, quench_runtime::static_atom!("resolvedOptions"), resolved_options)?;
        let supported =
            self.native_in(Native::IntlListFormatSupportedLocalesOf, global, Some(global));
        self.set_builtin_function_name(supported, quench_runtime::static_atom!("supportedLocalesOf"))?;
        self.set_builtin_value_named(constructor, quench_runtime::static_atom!("supportedLocalesOf"), supported)
    }

    pub(super) fn intl_list_format_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.construct_intl_instance(p, args, new_target, Native::IntlListFormat, |vm, prototype| {
            let locales = vm.canonical_locale_list(p, args.first().copied())?;
            let locale = locales.first().cloned().unwrap_or_else(|| "en-US".into());
            let (style, kind) = vm.list_format_options(p, args.get(1).copied())?;

            let instance = vm.allocate_object(Self::empty_object(prototype));
            vm.set_hidden_string(instance, HiddenSlot::ListFormatLocale, &locale)?;
            vm.set_hidden_string(instance, HiddenSlot::ListFormatStyle, style.name())?;
            vm.set_hidden_string(instance, HiddenSlot::ListFormatType, kind.name())?;
            Ok(instance)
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

    pub(super) fn intl_list_format_format(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_slots_checked(p, this, (HiddenSlot::ListFormatLocale, "ListFormat"), |vm, _| {
            let parts = vm.list_format_parts(p, this, args.first().copied())?;
            let text = parts
                .iter()
                .flat_map(|part| part.value.units().iter())
                .collect::<Vec<_>>();
            Ok(vm.allocate_string(JsString::from_units(&text)))
        })
    }

    pub(super) fn intl_list_format_format_to_parts(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_slots_checked(p, this, (HiddenSlot::ListFormatLocale, "ListFormat"), |vm, _| {
            let parts = vm.list_format_parts(p, this, args.first().copied())?;
            vm.format_parts_array(parts.into_iter().map(|part| (part.kind, part.value, None)))
        })
    }

    pub(super) fn list_format_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_slots_checked(p, this, (HiddenSlot::ListFormatLocale, "ListFormat"), |vm, locale| {
            let kind =
                intl_slot_option::<ListType>(vm, p, this, HiddenSlot::ListFormatType, "ListFormat")?;
            let style =
                intl_slot_option::<ListStyle>(vm, p, this, HiddenSlot::ListFormatStyle, "ListFormat")?;
            vm.plain_object_from_rows(&[
                ("locale", OptionValue::Str(locale)),
                ("type", OptionValue::Str(kind.name().into())),
                ("style", OptionValue::Str(style.name().into())),
            ])
        })
    }

    fn list_format_parts(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
        value: Option<Value>,
    ) -> Result<Vec<ListPart>, JsError> {
        let value = value.unwrap_or(Value::UNDEFINED);
        self.with_call_roots([formatter, value], |vm| {
            let items = vm.list_items(p, value)?;
            let kind = intl_slot_option::<ListType>(
                vm,
                p,
                formatter,
                HiddenSlot::ListFormatType,
                "ListFormat",
            )?;
            let style = intl_slot_option::<ListStyle>(
                vm,
                p,
                formatter,
                HiddenSlot::ListFormatStyle,
                "ListFormat",
            )?;
            let locale = intl_slot_string(vm, p, formatter, HiddenSlot::ListFormatLocale, "ListFormat")?;
            Ok(join_list_parts(&items, &locale, kind, style))
        })
    }

    /// The strings the iterable `value` yields, none when it is undefined; a value that is not a
    /// string fails the iteration.
    fn list_items(&mut self, p: &ResidualProgram, value: Value) -> Result<Vec<JsString>, JsError> {
        let mut items = Vec::new();
        if !value.is_undefined() {
            let iterator = self.get_iterator(p, value)?;
            let iterator = self.iterator_get_direct(p, iterator)?;
            self.with_call_roots([iterator], |vm| {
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
        Ok(items)
    }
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
