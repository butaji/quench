//! Native code's state the VM holds (`NativeState`), and the hidden slots native objects keep.

use super::*;
use std::num::NonZeroU64;

/// Declares every hidden slot: the closed set of keys native objects keep their internal state
/// under. The enum and its key table come from this one list.
macro_rules! hidden_slots {
    ($($slot:ident = $key:literal,)*) => {
        /// A native object's hidden slot: internal state kept under a key no script can name.
        #[derive(Clone, Copy)]
        #[repr(u8)]
        pub enum HiddenSlot {
            $($slot,)*
        }

        impl HiddenSlot {
            /// Every slot's key, in declaration order.
            const KEYS: &'static [&'static str] = &[$($key,)*];
            /// The number of hidden slots.
            pub const COUNT: usize = Self::KEYS.len();

            /// The key the slot is stored under.
            pub fn key(self) -> &'static str {
                Self::KEYS[self as usize]
            }
        }
    };
}

hidden_slots! {
    CollatorLocale = "\0quench:intl-collator-locale",
    CollatorUsage = "\0quench:intl-collator-usage",
    CollatorSensitivity = "\0quench:intl-collator-sensitivity",
    CollatorIgnorePunctuation = "\0quench:intl-collator-ignore-punctuation",
    CollatorNumeric = "\0quench:intl-collator-numeric",
    CollatorCaseFirst = "\0quench:intl-collator-case-first",
    CollatorCollation = "\0quench:intl-collator-collation",
    CollatorBoundCompare = "\0quench:intl-collator-bound-compare",
    DateTimeFormatOptions = "\0quench:intl-datetime-options",
    DateTimeFormatResolved = "\0quench:intl-datetime-resolved-options",
    DateTimeFormatDate = "\0quench:intl-datetime-date",
    DateTimeFormatTime = "\0quench:intl-datetime-time",
    DateTimeFormatBound = "\0quench:intl-datetime-bound-format",
    DateTimeFormatTemporalDefaults = "\0quench:intl-datetime-temporal-defaults",
    DisplayNamesLocale = "\0quench:intl-display-names-locale",
    DisplayNamesType = "\0quench:intl-display-names-type",
    DisplayNamesStyle = "\0quench:intl-display-names-style",
    DisplayNamesFallback = "\0quench:intl-display-names-fallback",
    DisplayNamesLanguageDisplay = "\0quench:intl-display-names-language-display",
    DurationFormatLocale = "\0quench:intl-duration-format-locale",
    DurationFormatNumbering = "\0quench:intl-duration-format-numbering",
    DurationFormatStyle = "\0quench:intl-duration-format-style",
    DurationFormatBound = "\0quench:intl-duration-format-bound",
    DurationFormatFractionalDigits = "\0quench:intl-duration-format-fractional-digits",
    ListFormatLocale = "\0quench:intl-list-format-locale",
    ListFormatType = "\0quench:intl-list-format-type",
    ListFormatStyle = "\0quench:intl-list-format-style",
    IntlLocale = "\0quench:intl-locale",
    NumberFormatLocale = "\0quench:intl-number-format-locale",
    NumberFormatStyle = "\0quench:intl-number-format-style",
    NumberFormatCurrency = "\0quench:intl-number-format-currency",
    NumberFormatNumberingSystem = "\0quench:intl-number-format-numbering-system",
    NumberFormatUnit = "\0quench:intl-number-format-unit",
    NumberFormatUnitDisplay = "\0quench:intl-number-format-unit-display",
    NumberFormatGrouping = "\0quench:intl-number-format-use-grouping",
    NumberFormatMinInteger = "\0quench:intl-number-format-min-integer",
    NumberFormatSignDisplay = "\0quench:intl-number-format-sign-display",
    NumberFormatBound = "\0quench:intl-number-format-bound",
    NumberFormatMinFraction = "\0quench:intl-number-format-min-fraction",
    NumberFormatMaxSignificant = "\0quench:intl-number-format-max-significant",
    NumberFormatMaxFraction = "\0quench:intl-number-format-max-fraction",
    NumberFormatRoundingMode = "\0quench:intl-number-format-rounding-mode",
    NumberFormatCurrencyDisplay = "\0quench:intl-number-format-currency-display",
    NumberFormatCurrencySign = "\0quench:intl-number-format-currency-sign",
    NumberFormatNotation = "\0quench:intl-number-format-notation",
    NumberFormatCompactDisplay = "\0quench:intl-number-format-compact-display",
    NumberFormatGroupingMode = "\0quench:intl-number-format-grouping-mode",
    NumberFormatRoundingIncrement = "\0quench:intl-number-format-rounding-increment",
    NumberFormatRoundingPriority = "\0quench:intl-number-format-rounding-priority",
    NumberFormatTrailingZero = "\0quench:intl-number-format-trailing-zero-display",
    NumberFormatMinSignificant = "\0quench:intl-number-format-min-significant",
    PluralRulesLocale = "\0quench:intl-plural-rules-locale",
    PluralRulesType = "\0quench:intl-plural-rules-type",
    PluralRulesNotation = "\0quench:intl-plural-rules-notation",
    PluralRulesCompactDisplay = "\0quench:intl-plural-rules-compact-display",
    PluralRulesMinInteger = "\0quench:intl-plural-rules-minimum-integer",
    PluralRulesMinFraction = "\0quench:intl-plural-rules-minimum-fraction",
    PluralRulesMaxFraction = "\0quench:intl-plural-rules-maximum-fraction",
    PluralRulesMinSignificant = "\0quench:intl-plural-rules-minimum-significant",
    PluralRulesMaxSignificant = "\0quench:intl-plural-rules-maximum-significant",
    PluralRulesRoundingIncrement = "\0quench:intl-plural-rules-rounding-increment",
    PluralRulesRoundingMode = "\0quench:intl-plural-rules-rounding-mode",
    PluralRulesRoundingPriority = "\0quench:intl-plural-rules-rounding-priority",
    PluralRulesTrailingZero = "\0quench:intl-plural-rules-trailing-zero",
    RelativeLocale = "\0quench:intl-relative-locale",
    RelativeStyle = "\0quench:intl-relative-style",
    RelativeNumeric = "\0quench:intl-relative-numeric",
    RelativeNumberingSystem = "\0quench:intl-relative-numbering-system",
    SegmenterLocale = "\0quench:intl-segmenter-locale",
    SegmenterGranularity = "\0quench:intl-segmenter-granularity",
    SegmentsData = "\0quench:intl-segments-data",
    DurationYears = "\0quench:intl-duration-format:years",
    DurationYearsDisplay = "\0quench:intl-duration-format:yearsDisplay",
    DurationMonths = "\0quench:intl-duration-format:months",
    DurationMonthsDisplay = "\0quench:intl-duration-format:monthsDisplay",
    DurationWeeks = "\0quench:intl-duration-format:weeks",
    DurationWeeksDisplay = "\0quench:intl-duration-format:weeksDisplay",
    DurationDays = "\0quench:intl-duration-format:days",
    DurationDaysDisplay = "\0quench:intl-duration-format:daysDisplay",
    DurationHours = "\0quench:intl-duration-format:hours",
    DurationHoursDisplay = "\0quench:intl-duration-format:hoursDisplay",
    DurationMinutes = "\0quench:intl-duration-format:minutes",
    DurationMinutesDisplay = "\0quench:intl-duration-format:minutesDisplay",
    DurationSeconds = "\0quench:intl-duration-format:seconds",
    DurationSecondsDisplay = "\0quench:intl-duration-format:secondsDisplay",
    DurationMilliseconds = "\0quench:intl-duration-format:milliseconds",
    DurationMillisecondsDisplay = "\0quench:intl-duration-format:millisecondsDisplay",
    DurationMicroseconds = "\0quench:intl-duration-format:microseconds",
    DurationMicrosecondsDisplay = "\0quench:intl-duration-format:microsecondsDisplay",
    DurationNanoseconds = "\0quench:intl-duration-format:nanoseconds",
    DurationNanosecondsDisplay = "\0quench:intl-duration-format:nanosecondsDisplay",
    NamespaceGroupHolder = "\0quench:namespace-group-holder",
    NamespaceGroupIndex = "\0quench:namespace-group-index",
}

/// Native code's state: native frames and roots, the native table and compiled-tier bookkeeping.
#[quench_macros::test_visible]
pub struct NativeState {
    /// Typed array views' element addresses by view (`typed_array_access::TypedViewCache`).
    pub(super) typed_views: typed_array_access::TypedViewCache,
    /// VM-wide running-job admission for native microtask checkpoints.
    pub(super) microtask_running: bool,
    pub(super) table: builtins::NativeTable,
    pub(super) stack_frames: Vec<(usize, String)>,
    /// Emptied root lists of finished native calls, reused by the next `NativeContext`.
    pub(crate) root_lists: Vec<Vec<RootId>>,
    /// The environments native Wasm code holds across its calls into other instances.
    pub roots: Box<crate::vm::engine_types::NativeRoots>,
    pub execution_rejections: u64,
    /// Numeric function bodies whose compile runs on the code generator's thread (`Vm::js_tier_compile`).
    pub js_tier_pending: FxHashMap<
        (ProgramId, u32),
        native_code::OffThread<Option<crate::vm::engine_types::NumericImage>>,
    >,
    #[cfg(feature = "native-execution")]
    pub program_resolver: Option<Box<engine_types::NativeProgramResolver>>,
    /// The native each intrinsic name read so far stands for (`bytecode::intrinsic_name_native`),
    /// indexed by atom and recorded by its first read (`load_name_resolve_miss`); it lives as long
    /// as the atoms.
    pub intrinsics: Vec<Option<Native>>,
    /// Each hidden slot's atom (`Vm::hidden_atom`), by slot; found on first use and forgotten when
    /// the atom table is rebuilt.
    pub(super) hidden_atoms: [std::cell::Cell<Option<Atom>>; HiddenSlot::COUNT],
    /// The collation `String.prototype.localeCompare` resolves without locales or options
    /// (`Vm::locale_compare_collation`); the host's default locale fixes it.
    pub default_collation: Option<std::rc::Rc<intl_core::Collation>>,
    /// Seeded on the first `Math.random` call and reset for each installed realm.
    pub(super) random_state: Option<NonZeroU64>,
}

impl NativeState {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
        Self {
            typed_views: Default::default(),
            microtask_running: false,
            table: Default::default(),
            stack_frames: vec![],
            root_lists: vec![],
            roots: crate::vm::engine_types::NativeRoots::new(),
            execution_rejections: 0,
            js_tier_pending: FxHashMap::default(),
            #[cfg(feature = "native-execution")]
            program_resolver: None,
            intrinsics: Vec::new(),
            hidden_atoms: std::array::from_fn(|_| std::cell::Cell::new(None)),
            default_collation: None,
            random_state: None,
        }
    }

    /// Restarts the realm's random sequence without drawing a seed until it is used.
    pub(super) fn reset_random_state(&mut self) {
        self.random_state = None;
    }

    /// Forgets every hidden slot's atom, as the atom table is rebuilt and its atoms renumbered.
    pub(super) fn forget_hidden_atoms(&self) {
        for atom in &self.hidden_atoms {
            atom.set(None);
        }
    }
}

#[cfg(test)]
mod random_state_tests {
    use super::*;

    #[test]
    fn native_state_starts_without_seeding_random() {
        assert_eq!(NativeState::new().random_state, None);
    }
}

impl Vm {
    /// The atom a hidden slot's key is interned as, if the atom exists: looked up on first use,
    /// then read from `NativeState::hidden_atoms` without hashing.
    #[inline(always)]
    pub fn hidden_atom(&self, slot: HiddenSlot) -> Option<Atom> {
        let cached = &self.native.hidden_atoms[slot as usize];
        match cached.get() {
            None => {
                let atom = self.lookup_atom(slot.key())?;
                cached.set(Some(atom));
                Some(atom)
            }
            atom => atom,
        }
    }

    /// The atom a hidden slot's key is interned as, interned on first use.
    pub fn hidden_atom_interned(&mut self, slot: HiddenSlot) -> Atom {
        match self.hidden_atom(slot) {
            Some(atom) => atom,
            None => {
                let atom = self.intern_atom(slot.key());
                self.native.hidden_atoms[slot as usize].set(Some(atom));
                atom
            }
        }
    }
}
