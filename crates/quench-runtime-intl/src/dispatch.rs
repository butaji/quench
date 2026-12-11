//! The layer's entries the VM core calls (`quench_runtime::vm::layer_hooks`).
use crate::intl_prelude::*;
use quench_runtime::vm::layer_hooks::intl_signatures as signatures;

mod constructors;
mod intl;
mod temporal;

use constructors::IntlConstructorTailVm;
use intl::IntlNativeVm;

#[quench_macros::ext(IntlTemporalDispatch)]
impl Vm {
    /// The Intl and Temporal natives the core's `call_native_table` hands over. The Intl and
    /// Temporal families are split across the `intl` and `temporal` modules.
    fn intl_temporal_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalInitialize => self.install_temporal(p).map(|()| Value::UNDEFINED),
            Native::TemporalToLocaleString => match self.heap_reads().get(this) {
                Some(Cell::TemporalDuration { .. }) => {
                    self.temporal_duration_to_locale_string(p, this, args)
                }
                _ => self.temporal_to_locale_string(p, this, args),
            },
            _ => self.intl_number_route(p, native, this, args),
        }
    }

    /// The Intl and Temporal constructors the core's `construct_native_with_new_target` hands over.
    fn intl_temporal_constructor(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlNumberFormat => self.intl_number_format_construct(p, args, new_target),
            Native::IntlCollator => self.intl_collator_construct(p, args, new_target),
            Native::IntlPluralRules => self.intl_plural_rules_construct(p, args, new_target),
            Native::IntlDateTimeFormat => self.intl_date_time_format_construct(p, args, new_target),
            Native::IntlDisplayNames => self.intl_display_names_construct(p, args, new_target),
            Native::IntlDurationFormat => self.intl_duration_format_construct(p, args, new_target),
            Native::IntlListFormat => self.intl_list_format_construct(p, args, new_target),
            _ => self.intl_constructor_tail(p, native, args, new_target),
        }
    }
}

macro_rules! define {
    ($($symbol:ident: $name:ident = |$($arg:ident: $ty:ty),*| -> $ret:ty $body:block)*) => {
        $(
            #[unsafe(no_mangle)]
            pub fn $symbol($($arg: $ty),*) -> $ret $body
            const _: signatures::$name = $symbol;
        )*
    };
}

define! {
    quench_layer_intl_temporal_call: intl_temporal_call = |vm: &mut Vm, p: &ResidualProgram, native: Native, this: Value, args: &[Value]| -> Result<Value, JsError> { vm.intl_temporal_native(p, native, this, args) }
    quench_layer_intl_temporal_construct: intl_temporal_construct = |vm: &mut Vm, p: &ResidualProgram, native: Native, args: &[Value], new_target: Value| -> Result<Value, JsError> { vm.intl_temporal_constructor(p, native, args, new_target) }
    quench_layer_intl_format_primitive: intl_format_primitive = |vm: &mut Vm, p: &ResidualProgram, value: Value, args: &[Value]| -> Result<Value, JsError> { vm.intl_format_primitive(p, value, args) }
    quench_layer_install_intl_for_realm: install_intl_for_realm = |vm: &mut Vm, p: &ResidualProgram, global: Value, object_prototype: Value| -> Result<(), JsError> { vm.install_intl_for_realm(p, global, object_prototype) }
    quench_layer_date_to_locale_string: date_to_locale_string = |vm: &mut Vm, p: &ResidualProgram, native: Native, this: Value, args: &[Value]| -> Result<Value, JsError> { vm.date_to_locale_string(p, native, this, args) }
    quench_layer_temporal_instant_constructor: temporal_instant_constructor = |vm: &mut Vm, p: &ResidualProgram| -> Result<Value, JsError> { vm.temporal_instant_constructor(p) }
    quench_layer_make_temporal_instant: make_temporal_instant = |vm: &mut Vm, p: &ResidualProgram, epoch: i128, new_target: Value| -> Result<Value, JsError> { vm.make_temporal_instant(p, epoch, new_target) }
    quench_layer_canonical_locale_list: canonical_locale_list = |vm: &mut Vm, p: &ResidualProgram, locales: Option<Value>| -> Result<Vec<String>, JsError> { vm.canonical_locale_list(p, locales) }
    quench_layer_locale_compare_collation: locale_compare_collation = |vm: &mut Vm, p: &ResidualProgram, locales: Value, options: Value| -> Result<std::rc::Rc<intl_core::Collation>, JsError> { vm.locale_compare_collation(p, locales, options) }
    quench_layer_intl_segment_iterator_next: intl_segment_iterator_next = |vm: &mut Vm, p: &ResidualProgram, iterator: Value| -> Result<Value, JsError> { vm.intl_segment_iterator_next(p, iterator) }
}
