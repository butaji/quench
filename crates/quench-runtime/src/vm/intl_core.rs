//! The Intl data the VM core keeps (the Intl and Temporal behaviour is the
//! `quench-runtime-intl` layer crate): the realm's default collation, which the lane's
//! in-place `localeCompare` reads, and each Intl constructor's per-realm prototypes.
use super::*;

/// A collator's resolved collation, which each comparison reuses (`quench_intl::ResolvedCollator`).
/// A build without `intl` compares nothing (`localeCompare` is refused before it reaches a
/// collation), so the type is a zero-sized placeholder.
#[cfg(feature = "intl")]
pub struct Collation(pub quench_intl::ResolvedCollator);
#[cfg(not(feature = "intl"))]
pub struct Collation(());

impl Collation {
    #[cfg(feature = "intl")]
    pub fn compare(&self, left: &str, right: &str) -> f64 {
        self.0.compare(left, right)
    }
    #[cfg(not(feature = "intl"))]
    pub fn compare(&self, _left: &str, _right: &str) -> f64 {
        0.0
    }
}

impl Vm {
    pub const fn intl_constructor_prototype(constructor: Native) -> Option<IntlIntrinsic> {
        match collation_constructor_prototype(constructor) {
            Some(intrinsic) => Some(intrinsic),
            None => format_constructor_prototype(constructor),
        }
    }
}

/// The prototypes of the collation and number, date, list and segmentation constructors.
const fn collation_constructor_prototype(constructor: Native) -> Option<IntlIntrinsic> {
    Some(match constructor {
        Native::IntlCollator => IntlIntrinsic::CollatorPrototype,
        Native::IntlNumberFormat => IntlIntrinsic::NumberFormatPrototype,
        Native::IntlDateTimeFormat => IntlIntrinsic::DateTimeFormatPrototype,
        Native::IntlListFormat => IntlIntrinsic::ListFormatPrototype,
        Native::IntlSegmenter => IntlIntrinsic::SegmenterPrototype,
        _ => return None,
    })
}

/// The prototypes of the display-name, plural, relative-time, duration and locale constructors.
const fn format_constructor_prototype(constructor: Native) -> Option<IntlIntrinsic> {
    Some(match constructor {
        Native::IntlDisplayNames => IntlIntrinsic::DisplayNamesPrototype,
        Native::IntlPluralRules => IntlIntrinsic::PluralRulesPrototype,
        Native::IntlRelativeTimeFormat => IntlIntrinsic::RelativeTimeFormatPrototype,
        Native::IntlDurationFormat => IntlIntrinsic::DurationFormatPrototype,
        Native::IntlLocale => IntlIntrinsic::LocalePrototype,
        _ => return None,
    })
}
