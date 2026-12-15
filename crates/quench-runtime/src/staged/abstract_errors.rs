//! The Error classes the solve types: the realm's Error constructors (`Native::Error` and its siblings), the records a
//! construction of one makes (an error site, tagged with its class and holding its message), and the sites that are
//! Error records. A site's class is a fact of the object table (`Objects::errors`); the layout the storage gives such a
//! site is `error_class`'s.
use super::abstract_frame::Slot;
use super::abstract_stage::{Abstract, Points, Site};
use super::error_class::ErrorClass;
use crate::ValueType;
use crate::heap::Native;
use crate::typed_ir::Type;

/// The realm native that constructs Error class `class`.
pub(super) fn error_native(class: ErrorClass) -> Native {
    match class {
        ErrorClass::Error => Native::Error,
        ErrorClass::TypeError => Native::TypeError,
        ErrorClass::RangeError => Native::RangeError,
        ErrorClass::ReferenceError => Native::ReferenceError,
    }
}

/// The Error class realm native `native` constructs, where it is an Error constructor.
pub(super) fn native_error(native: Native) -> Option<ErrorClass> {
    ErrorClass::ALL
        .into_iter()
        .find(|&class| error_native(class) == native)
}

impl Abstract {
    /// The Error class of the records `site` names, where the site is an Error record's.
    pub fn error_class(&self, site: Site) -> Option<ErrorClass> {
        self.objects.errors.get(&site).copied()
    }

    /// Every site that is an Error record's, with its class, in site order.
    pub fn error_sites(&self) -> impl Iterator<Item = (Site, ErrorClass)> + '_ {
        self.objects
            .errors
            .iter()
            .map(|(&site, &class)| (site, class))
    }

    /// Whether `slot` holds records, and every record it may hold is an Error record.
    pub fn only_error_records(&self, slot: Slot) -> bool {
        let sites = self.sites(slot.value);
        !sites.is_empty() && sites.iter().all(|&site| self.error_class(site).is_some())
    }

    /// A construction of Error class `class` (`Made::Error`, a `new` or a plain call): its record, a fresh site, is an
    /// Error record of that class holding its message (`error_class::MESSAGE_WORD`), where `message_of` gives one. Any
    /// other message makes a record the solve does not see into, so it is released.
    #[cold]
    pub(super) fn error_construction(
        &mut self,
        record: Slot,
        class: ErrorClass,
        message: Slot,
    ) -> Slot {
        let &[site] = self.sites(record.value) else {
            self.release([record]);
            return record;
        };
        let Some(message) = self.message_of(message) else {
            self.release([record]);
            return record;
        };
        self.objects.errors.insert(site, class);
        let atom = self.objects.message;
        self.named_store(record, atom, message);
        self.definite_fields(record, &[atom]);
        record
    }

    /// The message an Error record holds for a construction that passed `message`: the message itself where it is a
    /// string; the empty string where it is `undefined` as a constant, which is what a construction with no message
    /// passes (`Error()`, `Error(undefined)`; `Error.prototype.message` reads as ""); `None` for any other value.
    fn message_of(&self, message: Slot) -> Option<Slot> {
        if message.ty.is_subtype(Type::language(ValueType::Undefined)) {
            return message
                .value
                .word
                .as_constant()
                .is_some()
                .then(|| self.empty_message())
                .flatten();
        }
        message
            .ty
            .is_subtype(Type::language(ValueType::String))
            .then_some(message)
    }

    /// The empty string as a value: the program's text of it (`ProgramSet::empty_text`).
    fn empty_message(&self) -> Option<Slot> {
        let text = self.objects.empty?;
        let mut slot = Slot::of_type(Type::language(ValueType::String));
        slot.value.points = Points::string(text);
        Some(slot)
    }
}
