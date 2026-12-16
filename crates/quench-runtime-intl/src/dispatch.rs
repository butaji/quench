//! The layer's entries the VM core calls (`quench_runtime::vm::layer_hooks`).
use crate::intl_prelude::*;
use quench_runtime::for_each_intl_hook;
use quench_runtime::native_family;

pub(crate) mod constructors;
pub(crate) mod intl;
pub(crate) mod temporal;

use constructors::{ConstructorNative, IntlConstructorVm};
use intl::{
    DateTimeFormatNative, IntlNativeVm, IntlTextMoreNative, IntlTextNative, LocaleNamespaceNative,
    NumberFormatNative, PluralRulesNative,
};
use temporal::{
    CalendarProjectionArithmeticNative, CalendarProjectionMoreNative, CalendarProjectionNative,
    DurationNative, InstantNative, NowNative, PlainDateConversionNative, PlainDateMoreNative,
    PlainDateNative, PlainDateTimeFieldNative, PlainDateTimeMethodNative, PlainDateTimeMoreNative,
    PlainDateTimeNative,
    PlainTimeNative, ProjectionStringNative, ZonedDateTimeFieldNative, ZonedDateTimeMoreNative,
    ZonedDateTimeNative,
};
use temporal::calendar::TemporalCalendarRoutes;
use temporal::date::TemporalDateRoutes;
use temporal::date_time::TemporalDateTimeRoutes;
use temporal::time::TemporalTimeRoutes;
use temporal::zoned::TemporalZonedRoutes;

native_family! {
    /// The Temporal installer, and the `toLocaleString` method the Temporal prototypes share.
    pub(crate) EntryNative {
        Initialize => TemporalInitialize,
        ToLocaleString => TemporalToLocaleString,
    }
}

native_family! {
    /// The Date prototype's locale-string methods.
    pub(crate) DateLocaleNative {
        String => DateToLocaleString,
        DateString => DateToLocaleDateString,
        TimeString => DateToLocaleTimeString,
    }
}

/// The family an Intl or Temporal native belongs to, with the member it is. `of` classifies a
/// native once, at the entry; each family's handler then matches every member of its family.
pub(crate) enum IntlCall {
    Entry(EntryNative),
    NumberFormat(NumberFormatNative),
    IntlText(IntlTextNative),
    IntlTextMore(IntlTextMoreNative),
    PluralRules(PluralRulesNative),
    LocaleNamespace(LocaleNamespaceNative),
    DateTimeFormat(DateTimeFormatNative),
    Duration(DurationNative),
    PlainDate(PlainDateNative),
    PlainDateConversion(PlainDateConversionNative),
    PlainDateMore(PlainDateMoreNative),
    PlainDateTime(PlainDateTimeNative),
    PlainDateTimeMethod(PlainDateTimeMethodNative),
    PlainDateTimeField(PlainDateTimeFieldNative),
    PlainDateTimeMore(PlainDateTimeMoreNative),
    PlainTime(PlainTimeNative),
    CalendarProjection(CalendarProjectionNative),
    CalendarProjectionArithmetic(CalendarProjectionArithmeticNative),
    CalendarProjectionMore(CalendarProjectionMoreNative),
    ZonedDateTime(ZonedDateTimeNative),
    ZonedDateTimeField(ZonedDateTimeFieldNative),
    ZonedDateTimeMore(ZonedDateTimeMoreNative),
    Instant(InstantNative),
    Now(NowNative),
    ProjectionString(ProjectionStringNative),
}

impl IntlCall {
    /// The family `native` belongs to, or `None` for a native that is not an Intl or Temporal call.
    fn of(native: Native) -> Option<Self> {
        EntryNative::of(native)
            .map(Self::Entry)
            .or_else(|| NumberFormatNative::of(native).map(Self::NumberFormat))
            .or_else(|| IntlTextNative::of(native).map(Self::IntlText))
            .or_else(|| IntlTextMoreNative::of(native).map(Self::IntlTextMore))
            .or_else(|| PluralRulesNative::of(native).map(Self::PluralRules))
            .or_else(|| LocaleNamespaceNative::of(native).map(Self::LocaleNamespace))
            .or_else(|| DateTimeFormatNative::of(native).map(Self::DateTimeFormat))
            .or_else(|| DurationNative::of(native).map(Self::Duration))
            .or_else(|| PlainDateNative::of(native).map(Self::PlainDate))
            .or_else(|| PlainDateConversionNative::of(native).map(Self::PlainDateConversion))
            .or_else(|| PlainDateMoreNative::of(native).map(Self::PlainDateMore))
            .or_else(|| PlainDateTimeNative::of(native).map(Self::PlainDateTime))
            .or_else(|| PlainDateTimeMethodNative::of(native).map(Self::PlainDateTimeMethod))
            .or_else(|| PlainDateTimeFieldNative::of(native).map(Self::PlainDateTimeField))
            .or_else(|| PlainDateTimeMoreNative::of(native).map(Self::PlainDateTimeMore))
            .or_else(|| PlainTimeNative::of(native).map(Self::PlainTime))
            .or_else(|| CalendarProjectionNative::of(native).map(Self::CalendarProjection))
            .or_else(|| {
                CalendarProjectionArithmeticNative::of(native)
                    .map(Self::CalendarProjectionArithmetic)
            })
            .or_else(|| CalendarProjectionMoreNative::of(native).map(Self::CalendarProjectionMore))
            .or_else(|| ZonedDateTimeNative::of(native).map(Self::ZonedDateTime))
            .or_else(|| ZonedDateTimeFieldNative::of(native).map(Self::ZonedDateTimeField))
            .or_else(|| ZonedDateTimeMoreNative::of(native).map(Self::ZonedDateTimeMore))
            .or_else(|| InstantNative::of(native).map(Self::Instant))
            .or_else(|| NowNative::of(native).map(Self::Now))
            .or_else(|| ProjectionStringNative::of(native).map(Self::ProjectionString))
    }
}

#[quench_macros::ext(IntlTemporalDispatch)]
impl Vm {
    /// The Intl and Temporal natives the core's `TABLE_ROUTES` hands over.
    fn intl_temporal_call(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(call) = IntlCall::of(native) else {
            return Err(self.unclassified_native_error(p, native));
        };
        match call {
            IntlCall::Entry(c) => self.intl_entry(p, c, this, args),
            IntlCall::NumberFormat(c) => self.intl_number_route(p, c, this, args),
            IntlCall::IntlText(c) => self.intl_text_route(p, c, this, args),
            IntlCall::IntlTextMore(c) => self.intl_text_more_route(p, c, this, args),
            IntlCall::PluralRules(c) => self.intl_plural_rules_route(p, c, this, args),
            IntlCall::LocaleNamespace(c) => self.intl_locale_namespace_route(p, c, this, args),
            IntlCall::DateTimeFormat(c) => self.intl_date_time_format_route(p, c, this, args),
            _ => self.temporal_native_route(p, call, this, args),
        }
    }

    /// The Temporal natives of the families past the Intl ones, by their plain and calendar halves.
    fn temporal_native_route(
        &mut self,
        p: &ResidualProgram,
        call: IntlCall,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            IntlCall::Duration(c) => self.temporal_duration_native(p, c, this, args),
            IntlCall::PlainDate(c) => self.temporal_plain_date_route(p, c, this, args),
            IntlCall::PlainDateConversion(c) => {
                self.temporal_plain_date_conversion_route(p, c, this, args)
            }
            IntlCall::PlainDateMore(c) => self.temporal_plain_date_more_route(p, c, this, args),
            IntlCall::PlainDateTime(c) => self.temporal_plain_date_time_route(p, c, this, args),
            IntlCall::PlainDateTimeMethod(c) => self.temporal_plain_date_time_method_route(p, c, this, args),
            IntlCall::PlainDateTimeField(c) => self.temporal_plain_date_time_field_route(p, c, this),
            IntlCall::PlainDateTimeMore(c) => {
                self.temporal_plain_date_time_more_route(p, c, this, args)
            }
            IntlCall::PlainTime(c) => self.temporal_plain_time_route(p, c, this, args),
            _ => self.temporal_zoned_native_route(p, call, this, args),
        }
    }

    /// The calendar-projection, zoned, instant, now and projection natives.
    fn temporal_zoned_native_route(
        &mut self,
        p: &ResidualProgram,
        call: IntlCall,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            IntlCall::CalendarProjection(c) => {
                self.temporal_calendar_projection_route(p, c, this, args)
            }
            IntlCall::CalendarProjectionArithmetic(c) => {
                self.temporal_calendar_projection_arithmetic_route(p, c, this, args)
            }
            IntlCall::CalendarProjectionMore(c) => {
                self.temporal_calendar_projection_more_route(p, c, this, args)
            }
            IntlCall::ZonedDateTime(c) => self.temporal_zoned_date_time_route(p, c, this, args),
            IntlCall::ZonedDateTimeField(c) => {
                self.temporal_zoned_date_time_field_route(p, c, this)
            }
            IntlCall::ZonedDateTimeMore(c) => {
                self.temporal_zoned_date_time_more_route(p, c, this)
            }
            IntlCall::Instant(c) => self.temporal_instant_native(p, c, this, args),
            IntlCall::Now(c) => self.temporal_now_native(p, c, args),
            IntlCall::ProjectionString(c) => {
                crate::temporal_date_projection::native(self, p, c, this, args)
            }
            _ => unreachable!("the families before this one route their natives"),
        }
    }

    /// The Intl and Temporal constructors the core's `construct_native_with_new_target` hands over.
    fn intl_temporal_construct(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let Some(call) = ConstructorNative::of(native) else {
            return Err(self.unclassified_native_error(p, native));
        };
        self.intl_constructor(p, call, args, new_target)
    }

    /// The realm's `Temporal.Instant` constructor, the intrinsic the `Instant` natives read.
    fn temporal_instant_constructor(&mut self, p: &ResidualProgram) -> Result<Value, JsError> {
        self.temporal_intrinsic(p, "Instant")
    }

    /// The installer and the Temporal `toLocaleString`, which answers a Duration itself.
    fn intl_entry(
        &mut self,
        p: &ResidualProgram,
        call: EntryNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            EntryNative::Initialize => self.install_temporal(p).map(|()| Value::UNDEFINED),
            EntryNative::ToLocaleString => {
                if let Some(Cell::TemporalDuration { .. }) = self.heap_reads().get(this) {
                    self.temporal_duration_to_locale_string(p, this, args)
                } else {
                    self.temporal_to_locale_string(p, this, args)
                }
            }
        }
    }

    /// The Date prototype's locale-string method a native names.
    fn intl_date_to_locale_string(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(call) = DateLocaleNative::of(native) else {
            return Err(self.type_error(p, format!("not a Date locale native: {native:?}")));
        };
        self.date_to_locale_string(p, call, this, args)
    }

    /// The error for a native that no family of this layer claims.
    fn unclassified_native_error(&mut self, p: &ResidualProgram, native: Native) -> JsError {
        self.type_error(p, format!("not an Intl or Temporal native: {native:?}"))
    }
}

/// Each entry's link-time symbol, which calls the `Vm` method of the entry's name.
macro_rules! define_entries {
    ($($(#[$meta:meta])* fn $name:ident($vm:ident: $vm_ty:ty, $p:ident: $p_ty:ty $(, $arg:ident: $ty:ty)*) -> Result<$ok:ty, $err:ty> => $symbol:ident;)*) => {
        $(
            $(#[$meta])*
            #[unsafe(no_mangle)]
            pub fn $symbol($vm: $vm_ty, $p: $p_ty $(, $arg: $ty)*) -> Result<$ok, $err> {
                $vm.$name($p $(, $arg)*)
            }
        )*
    };
}

for_each_intl_hook!(define_entries);
