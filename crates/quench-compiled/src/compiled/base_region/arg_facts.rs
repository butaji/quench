//! The facts a caller proves of a call's arguments (`ArgFacts`): the key a callee variant is selected by. Where the
//! caller's link guarantees an argument's languages and exact shape, the callee's entry need not test them again, so a
//! variant keyed by these facts drops those rows; a caller whose facts change retires its own link and re-plans it, so no
//! run-time check is added. This module holds the key and its coverage tests only.

use super::super::declared_checks::{NUMBER, OBJECT_PLAIN};
use quench_bjit::call_record::MAX_DIRECT_ARGC;
use quench_runtime::bytecode::Register;

/// Every language bit set: an argument of any value (`typed_ir::lattice::ANY_LANGUAGES`).
const UNKNOWN_LANGUAGES: u16 = u16::MAX;

/// The exact shape of an object argument the caller proved (`Proved::shapes`): its shape, its prototype link where the
/// proof names one (`None`: the shape alone), and whether its values are in flat form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExactShape {
    pub shape: u32,
    pub link: Option<u32>,
    pub flat: bool,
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

    /// A proven Number (`call_args::proven_arguments`).
    pub const NUMBER: Self = Self {
        languages: NUMBER,
        shape: None,
    };

    /// A plain direct object, with the exact shape the caller proved of it, if any.
    pub const fn plain_object(shape: Option<ExactShape>) -> Self {
        Self {
            languages: OBJECT_PLAIN,
            shape,
        }
    }

    /// Whether every value this fact allows is one of the `declared` languages, so the callee's entry test of them
    /// (`Heap::Declared`) is guaranteed by the caller.
    pub const fn within(self, declared: u16) -> bool {
        self.languages & !declared == 0
    }
}

/// The facts a call proves of its arguments, by position: `args[k]` is argument `k`, unknown past the call's arguments
/// and past `MAX_DIRECT_ARGC`, which no direct row passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArgFacts {
    pub args: [ArgFact; MAX_DIRECT_ARGC],
}

impl ArgFacts {
    /// No argument proved: the key of a callee's generic variant.
    pub const UNKNOWN: Self = Self {
        args: [ArgFact::UNKNOWN; MAX_DIRECT_ARGC],
    };

    /// The key of a call at `window` of `argc` arguments. `proven_args` is the caller's mask of proven Numbers (bit `k`:
    /// argument `k`, `call_args::proven_arguments`), which wins over an object proof of the same register. `object`
    /// names a register the caller proved a plain object, with its exact shape where one was proved.
    pub fn of_call(
        window: Register,
        argc: u16,
        proven_args: u64,
        object: impl Fn(Register) -> Option<Option<ExactShape>>,
    ) -> Self {
        let mut args = [ArgFact::UNKNOWN; MAX_DIRECT_ARGC];
        let count = usize::from(argc).min(MAX_DIRECT_ARGC);
        for (k, fact) in args.iter_mut().enumerate().take(count) {
            *fact = argument_fact(proven_args, k, object(window + k as Register));
        }
        Self { args }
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

/// The fact of an argument at position `k`: a Number where its bit of `proven_args` is set, else the object proof.
fn argument_fact(proven_args: u64, k: usize, object: Option<Option<ExactShape>>) -> ArgFact {
    if (proven_args >> k) & 1 == 1 {
        ArgFact::NUMBER
    } else {
        object.map_or(ArgFact::UNKNOWN, ArgFact::plain_object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: ExactShape = ExactShape {
        shape: 7,
        link: Some(3),
        flat: false,
    };

    #[test]
    fn numbers_and_objects_key_their_positions() {
        let plain = Some(SHAPE);
        let key = ArgFacts::of_call(4, 2, 0b1, |register| (register == 5).then_some(plain));
        assert_eq!(key.at(0), ArgFact::NUMBER);
        assert_eq!(key.at(1), ArgFact::plain_object(plain));
        assert_eq!(key.at(2), ArgFact::UNKNOWN);
    }

    #[test]
    fn declared_languages_cover_only_their_subsets() {
        let key = ArgFacts::of_call(0, 1, 0, |_| Some(None));
        assert!(key.guarantees_languages(0, OBJECT_PLAIN | NUMBER));
        assert!(!key.guarantees_languages(0, NUMBER));
        assert!(!ArgFacts::UNKNOWN.guarantees_languages(0, u16::MAX - 1));
    }

    #[test]
    fn a_shape_guarantee_names_its_link_and_form() {
        let key = ArgFacts::of_call(0, 1, 0, |_| Some(Some(SHAPE)));
        let shape_only = ExactShape {
            shape: 7,
            link: None,
            flat: false,
        };
        let flat = ExactShape {
            flat: true,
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
