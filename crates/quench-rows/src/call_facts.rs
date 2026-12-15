//! The facts a caller proves of a call's arguments (`ArgFacts`): the key a callee variant is selected by. Where the
//! caller's link guarantees an argument's languages and exact shape, the callee's entry need not test them again, so a
//! variant keyed by these facts drops those rows; a caller whose facts change retires its own link and re-plans it, so no
//! run-time check is added. The key is data both the runtime (`DirectCallee`) and the compiled tier name, so it lives here.

use quench_bjit::call_record::MAX_DIRECT_ARGC;

/// Every language bit set: an argument of any value (`typed_ir::lattice::ANY_LANGUAGES`).
pub const UNKNOWN_LANGUAGES: u16 = u16::MAX;

/// The exact shape of an object argument the caller proved (`Proved::shapes`): its shape, its prototype link where the
/// proof names one (`None`: the shape alone), and the layout the caller proved it holds (`None`: no form proof). A layout
/// is the shape with its prototype link, flags and storage form, so one word proves the form too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExactShape {
    pub shape: u32,
    pub link: Option<u32>,
    pub layout: Option<u32>,
}

impl ExactShape {
    /// Whether this proven shape guarantees `wanted` (a check the callee's entry makes): the same shape, the same link
    /// where `wanted` names one, and the same layout where `wanted` names one.
    pub fn guarantees(self, wanted: ExactShape) -> bool {
        self.shape == wanted.shape
            && (wanted.link.is_none() || self.link == wanted.link)
            && (wanted.layout.is_none() || self.layout == wanted.layout)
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

    /// The key of a call of `argc` arguments whose argument `k` is `fact(window + k)`, where `window` is the call's
    /// first argument register. Arguments past `MAX_DIRECT_ARGC` take no fact.
    pub fn of_call(window: u16, argc: u16, fact: impl Fn(u16) -> ArgFact) -> Self {
        let mut args = [ArgFact::UNKNOWN; MAX_DIRECT_ARGC];
        let count = usize::from(argc).min(MAX_DIRECT_ARGC);
        for (k, slot) in args.iter_mut().enumerate().take(count) {
            *slot = fact(window + k as u16);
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

/// What a body's completing rows prove of the value it returns (`LaneMethod::returns`): whether it is a direct object, and
/// the layout that object holds where the body's proofs name one (a layout is only ever named of an object). A call's
/// destination takes it as its proof; `UNKNOWN` where nothing is proved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ReturnFact {
    pub object: bool,
    pub layout: Option<u32>,
}

impl ReturnFact {
    /// Nothing proved of the returned value.
    pub const UNKNOWN: Self = Self {
        object: false,
        layout: None,
    };

    /// The fact every one of `facts` holds: an object where all are, and the layout they all share. `UNKNOWN` for none.
    pub fn meet_all(mut facts: impl Iterator<Item = ReturnFact>) -> Self {
        let Some(first) = facts.next() else {
            return Self::UNKNOWN;
        };
        facts.fold(first, |meet, fact| Self {
            object: meet.object && fact.object,
            layout: meet.layout.filter(|layout| fact.layout == Some(*layout)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: ExactShape = ExactShape {
        shape: 7,
        link: Some(3),
        layout: None,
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
    fn languages_cover_only_their_subsets() {
        let key = ArgFacts::of_call(0, 1, |_| ArgFact::new(0b0110, None));
        assert!(key.guarantees_languages(0, 0b1110));
        assert!(!key.guarantees_languages(0, 0b0100));
        assert!(!ArgFacts::UNKNOWN.guarantees_languages(0, UNKNOWN_LANGUAGES - 1));
    }

    #[test]
    fn a_shape_guarantee_names_its_link_and_form() {
        let key = ArgFacts::of_call(0, 1, |_| ArgFact::new(1, Some(SHAPE)));
        let shape_only = ExactShape {
            shape: 7,
            link: None,
            layout: None,
        };
        let laid = ExactShape {
            layout: Some(9),
            ..shape_only
        };
        assert!(key.guarantees_shape(0, shape_only));
        assert!(!key.guarantees_shape(0, laid));
        let other_link = ExactShape {
            link: Some(4),
            ..shape_only
        };
        assert!(!key.guarantees_shape(0, other_link));
    }
}
