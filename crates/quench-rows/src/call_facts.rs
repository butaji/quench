//! The facts a caller proves of a call's arguments (`ArgFacts`): the key a callee variant is selected by. Where the
//! caller's link guarantees an argument's languages and exact shape, the callee's entry need not test them again, so a
//! variant keyed by these facts drops those rows; a caller whose facts change retires its own link and re-plans it, so no
//! run-time check is added. The key is data both the runtime (`DirectCallee`) and the compiled tier name, so it lives here.

use crate::binding::ShapeId;

use quench_bjit::call_record::MAX_DIRECT_ARGC;
pub use quench_edge::ArgFactBits;
use crate::specialization::{Specialization, SiteFact};

use quench_edge::{LayoutId, ShapeId};

use crate::lattice::Lattice;

/// The Number language bit (`ValueType::Number`), the bit an int32 refines.
pub const NUMBER_LANGUAGE: u16 = 1 << 3;

/// The Object language bit (`ValueType::Object`): the values whose shape an `ArgFact` constrains.
pub const OBJECT_LANGUAGE: u16 = 1 << 7;

/// The int32 refinement of the Number bit: the argument is a Number in the int32 range. It is no value type. A fact
/// holds it only with `NUMBER_LANGUAGE`, and a join keeps it only where every joined fact holds it (`join_all`).
pub const INT32_LANGUAGE: u16 = 1 << 9;

/// Every value-type bit: the languages an argument of any value may hold (`typed_ir::ANY_LANGUAGES`, without
/// the int32 refinement, which an argument of no proof lacks).
pub const UNKNOWN_LANGUAGES: u16 = !INT32_LANGUAGE;

/// The exact shape of an object argument the caller proved (`Proved::shapes`): its shape, its prototype link where the
/// proof names one (`None`: the shape alone), and whether its values are in flat form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExactShape {
    pub shape: ShapeId,
    pub link: Option<u32>,
    pub layout: Option<LayoutId>,
}

impl ExactShape {
    /// Whether this proven shape guarantees `wanted` (a check the callee's entry makes): the same shape, the same link
    /// where `wanted` names one, and the flat form where `wanted` requires it.
    pub fn guarantees(self, wanted: ExactShape) -> bool {
        self.shape == wanted.shape
            && (wanted.link.is_none() || self.link == wanted.link)
            && (!wanted.flat || self.flat)
    }
}

/// What the caller proves of one argument: the language bits it may hold (`declared_checks` bits), and the exact shape
/// where it proved an object's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArgFact {
    pub languages: u16,
    pub shape: Option<ExactShape>,
}

impl ArgFact {
    /// Nothing proved: the argument may be any value.
    pub const UNKNOWN: Self = Self {
        languages: UNKNOWN_LANGUAGES,
        shape: None,
    };

    /// A fact of the `languages` the argument may hold, with the exact shape proved of it, if any.
    pub const fn new(languages: u16, shape: Option<ExactShape>) -> Self {
        Self { languages, shape }
    }

    /// Whether every value this fact allows is one of the `declared` languages, so the callee's entry test of them
    /// (`Heap::Declared`) is guaranteed by the caller.
    pub const fn within(self, declared: u16) -> bool {
        self.languages & !declared == 0
    }
}

/// The facts a call proves of its arguments, by position: `args[k]` is argument `k`, unknown past the call's arguments
/// and past `MAX_DIRECT_ARGC`, which no direct row passes. `seen` holds the Number and int32 kinds the call's arguments
/// were observed to hold at run time (`ArgFactBits`, a widened observation), which a keyed body's entry need not test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArgFacts {
    pub args: [ArgFact; MAX_DIRECT_ARGC],
    pub seen: ArgFactBits,
}

impl ArgFacts {
    /// No argument proved: the key of a callee's generic variant.
    pub const UNKNOWN: Self = Self {
        args: [ArgFact::UNKNOWN; MAX_DIRECT_ARGC],
        seen: ArgFactBits::NONE,
    };

    /// The key of a call of `argc` arguments whose argument `k` is `fact(window + k)`, where `window` is the call's
    /// first argument register. Arguments past `MAX_DIRECT_ARGC` take no fact.
    pub fn of_call(window: u16, argc: u16, fact: impl Fn(u16) -> ArgFact) -> Self {
        let mut args = [ArgFact::UNKNOWN; MAX_DIRECT_ARGC];
        let count = usize::from(argc).min(MAX_DIRECT_ARGC);
        for (k, slot) in args.iter_mut().enumerate().take(count) {
            *slot = fact(window + k as u16);
        }
        Self { args, seen: ArgFactBits::NONE }
    }

    /// The key with the run-time kinds its call site was observed to hold, read through the registry: `observed` is the
    /// call's `Specialization` (`Specializations::observed_call`), so no caller can key unobserved kinds. `None` where
    /// the call was never observed, which keys no kinds.
    pub fn with_seen(self, observed: Option<&Specialization>) -> Self {
        let seen = match observed.map(Specialization::fact) {
            Some(SiteFact::Args(bits)) => bits,
            _ => ArgFactBits::NONE,
        };
        Self { seen, ..self }
    }

    /// Whether the key guarantees argument `k` is a Number (observed, `ArgFactBits::number`).
    pub fn guarantees_number(&self, k: usize) -> bool {
        self.seen.number(k)
    }

    /// Whether the key guarantees argument `k` is an int32 (observed, `ArgFactBits::int32`).
    pub fn guarantees_int32(&self, k: usize) -> bool {
        self.seen.int32(k)
    }

    /// The fact of argument `k`, unknown past the key.
    pub fn at(&self, k: usize) -> ArgFact {
        self.args.get(k).copied().unwrap_or(ArgFact::UNKNOWN)
    }

    /// Whether the key guarantees argument `k` is one of the `declared` languages (`ArgFact::within`).
    pub fn guarantees_languages(&self, k: usize, declared: u16) -> bool {
        self.at(k).within(declared)
    }

    /// Whether the key guarantees argument `k` has the `wanted` exact shape (`ExactShape::guarantees`).
    pub fn guarantees_shape(&self, k: usize, wanted: ExactShape) -> bool {
        self.at(k)
            .shape
            .is_some_and(|proven| proven.guarantees(wanted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: ExactShape = ExactShape {
        shape: ShapeId::from_raw(7),
        link: Some(3),
        flat: false,
    };

    #[test]
    fn facts_key_their_positions() {
        let fact = ArgFact::new(1, Some(SHAPE));
        let key = ArgFacts::of_call(4, 2, |register| if register == 5 { fact } else { ArgFact::UNKNOWN });
        assert_eq!(key.at(0), ArgFact::UNKNOWN);
        assert_eq!(key.at(1), fact);
        assert_eq!(key.at(2), ArgFact::UNKNOWN);
    }

    #[test]
    fn observed_kinds_key_their_positions() {
        let seen = ArgFactBits { numbers: 0b10, int32s: 0b10 };
        let key = ArgFacts { seen, ..ArgFacts::UNKNOWN };
        assert!(key.guarantees_number(1));
        assert!(key.guarantees_int32(1));
        assert!(!key.guarantees_number(0));
        assert_ne!(key, ArgFacts::UNKNOWN);
    }

    #[test]
    fn languages_cover_only_their_subsets() {
        let key = ArgFacts::of_call(0, 1, |_| ArgFact::new(0b0110, None));
        assert!(key.guarantees_languages(0, 0b1110));
        assert!(!key.guarantees_languages(0, 0b0100));
        assert!(!ArgFacts::UNKNOWN.guarantees_languages(0, UNKNOWN_LANGUAGES - 1));
    }

    #[test]
    fn a_return_joins_its_languages_and_keeps_a_shape_all_name() {
        let object = ArgFact::new(OBJECT_LANGUAGE | 1, Some(SHAPE));
        let joined = ArgFact::join_all([object, ArgFact::new(OBJECT_LANGUAGE | 2, Some(SHAPE))].into_iter());
        assert_eq!(joined, ArgFact::new(OBJECT_LANGUAGE | 3, Some(SHAPE)));
        let other_shape = ExactShape { shape: ShapeId::from_raw(8), ..SHAPE };
        let rival = ArgFact::new(OBJECT_LANGUAGE, Some(other_shape));
        assert_eq!(ArgFact::join_all([object, rival].into_iter()).shape, None);
        let number = ArgFact::new(NUMBER_LANGUAGE, None);
        assert_eq!(ArgFact::join_all([object, number].into_iter()).shape, Some(SHAPE));
        assert_eq!(ArgFact::join_all(std::iter::empty()), ArgFact::UNKNOWN);
    }

    #[test]
    fn an_empty_fact_joins_as_the_identity() {
        let object = ArgFact::new(OBJECT_LANGUAGE, Some(SHAPE));
        assert_eq!(ArgFact::BOTTOM.join(object), object);
        assert_eq!(object.join(ArgFact::BOTTOM), object);
        assert_eq!(object.meet(ArgFact::BOTTOM), ArgFact::BOTTOM);
    }

    #[test]
    fn a_meet_of_two_shapes_admits_no_object() {
        let left = ArgFact::new(OBJECT_LANGUAGE | NUMBER_LANGUAGE, Some(SHAPE));
        let right = ArgFact::new(OBJECT_LANGUAGE | NUMBER_LANGUAGE, Some(ExactShape { shape: ShapeId::from_raw(8), ..SHAPE }));
        assert_eq!(left.meet(right), ArgFact::new(NUMBER_LANGUAGE, None));
    }

    #[test]
    fn argument_facts_are_a_bounded_lattice() {
        let other_shape = ExactShape { shape: ShapeId::from_raw(8), ..SHAPE };
        assert_laws(&[
            ArgFact::INT32,
            ArgFact::new(NUMBER_LANGUAGE, None),
            ArgFact::new(OBJECT_LANGUAGE | NUMBER_LANGUAGE, Some(SHAPE)),
            ArgFact::new(OBJECT_LANGUAGE, Some(other_shape)),
            ArgFact::new(OBJECT_LANGUAGE, None),
            ArgFact::new(1 << 4, None),
        ]);
    }

    #[test]
    fn a_shape_guarantee_names_its_link_and_form() {
        let key = ArgFacts::of_call(0, 1, |_| ArgFact::new(1, Some(SHAPE)));
        let shape_only = ExactShape {
            shape: ShapeId::from_raw(7),
            link: None,
            flat: false,
        };
        let laid = ExactShape {
            layout: Some(LayoutId::from_raw(9)),
            ..shape_only
        };
        assert!(key.guarantees_shape(0, shape_only));
        assert!(!key.guarantees_shape(0, flat));
        let other_link = ExactShape {
            link: Some(4),
            ..shape_only
        };
        assert!(!key.guarantees_shape(0, other_link));
    }
}
