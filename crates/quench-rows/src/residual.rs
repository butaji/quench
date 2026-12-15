//! Residuals by their exits. A residual's type says whether it keeps any run-time exit: `Residual<Exact>` keeps none
//! (`Exact` is zero-sized), `Residual<Exiting>` keeps a non-empty list of them, each with the fact it drops
//! (`call_facts::Forget`). `Residual::classify` is the only way to a residual from its planned exits, so a residual
//! with an exit cannot be typed `Exact`. The Jones census is the number of exits the installed `Exiting` residuals keep,
//! read from their lists and never from trace lines.

use crate::call_facts::Forget;

mod sealed {
    pub trait Sealed {}
}

/// What a residual's type records of its exits: `Exact` or `Exiting`. Sealed, so the census has these two cases only.
pub trait Exits: sealed::Sealed {
    /// The exit census this type derives: none for `Exact`, the list's length for `Exiting`.
    fn census(&self) -> Certificate;
}

/// The exit census of one residual, derived from its type (`Exits::census`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Certificate {
    /// The run-time exit edges the residual keeps.
    pub exits: usize,
}

/// The class of a residual exit, as the census counts them: a guard that leaves the code, a helper's status (an outcome
/// the program observes), or a fast arm's miss into its helper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitClass {
    Guard,
    Status,
    Miss,
}

impl ExitClass {
    /// The class's position in a per-class census (`[guards, statuses, misses]`).
    pub const fn index(self) -> usize {
        match self {
            Self::Guard => 0,
            Self::Status => 1,
            Self::Miss => 2,
        }
    }

    /// The fact the exit drops, named by `Forget`: a guard and a miss run where no proof holds, and a status is a
    /// helper's return the signature table does not name.
    const fn reason(self) -> Forget {
        match self {
            Self::Guard | Self::Miss => Forget::Unproved,
            Self::Status => Forget::Native,
        }
    }
}

/// One exit a residual keeps: its class, and the reason (`Forget`) its fact is not known inside the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResidualExit {
    pub class: ExitClass,
    pub reason: Forget,
}

impl ResidualExit {
    pub const fn new(class: ExitClass) -> Self {
        Self { class, reason: class.reason() }
    }
}

/// A list of residual exits that is never empty: its first exit, then the rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NonEmptyExitList {
    first: ResidualExit,
    rest: Vec<ResidualExit>,
}

impl NonEmptyExitList {
    /// The list of `exits`; `None` when there are none.
    pub fn new(exits: Vec<ResidualExit>) -> Option<Self> {
        let mut exits = exits.into_iter();
        let first = exits.next()?;
        Some(Self { first, rest: exits.collect() })
    }

    /// The number of exits, at least one.
    pub fn count(&self) -> usize {
        1 + self.rest.len()
    }
}

/// No exits: a Jones-exact residual. Zero-sized.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exact;

/// At least one exit: its list is never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exiting(NonEmptyExitList);

impl sealed::Sealed for Exact {}
impl sealed::Sealed for Exiting {}

impl Exits for Exact {
    fn census(&self) -> Certificate {
        Certificate::default()
    }
}

impl Exits for Exiting {
    fn census(&self) -> Certificate {
        Certificate { exits: self.0.count() }
    }
}

/// A residual: the code it is, with the exits its type records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Residual<X: Exits, C = ()> {
    code: C,
    exits: X,
}

impl<X: Exits, C> Residual<X, C> {
    pub fn code(&self) -> &C {
        &self.code
    }

    pub fn certificate(&self) -> Certificate {
        self.exits.census()
    }
}

impl<C> Residual<Exact, C> {
    /// Classifies a residual of `code` by its planned exits: none makes it `Exact`, any makes it `Exiting`.
    pub fn classify(code: C, exits: Vec<ResidualExit>) -> Either<Self, Residual<Exiting, C>> {
        match NonEmptyExitList::new(exits) {
            None => Either::Left(Residual { code, exits: Exact }),
            Some(list) => Either::Right(Residual { code, exits: Exiting(list) }),
        }
    }
}

/// A residual classified by its exits: `Left` is `Exact`, `Right` is `Exiting`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Either<L, R> {
    Left(L),
    Right(R),
}

/// The installed residuals, counted by their types: an `Exact` one adds to the exact count, an `Exiting` one adds the
/// exits of its list to the Jones census.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    exact: usize,
    exiting: usize,
    jones: usize,
}

impl Installed {
    pub fn install<C>(&mut self, residual: &Either<Residual<Exact, C>, Residual<Exiting, C>>) {
        match residual {
            Either::Left(_) => self.exact += 1,
            Either::Right(residual) => {
                self.exiting += 1;
                self.jones += residual.certificate().exits;
            }
        }
    }

    /// The Jones census: the exit edges the installed `Exiting` residuals keep.
    pub fn jones_count(&self) -> usize {
        self.jones
    }

    pub fn exact_count(&self) -> usize {
        self.exact
    }

    pub fn exiting_count(&self) -> usize {
        self.exiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_exits_classify_exact_and_any_exit_classifies_exiting() {
        assert!(matches!(Residual::classify((), Vec::new()), Either::Left(_)));
        let exits = vec![ResidualExit::new(ExitClass::Status), ResidualExit::new(ExitClass::Miss)];
        match Residual::classify(7u32, exits) {
            Either::Right(residual) => {
                assert_eq!(residual.certificate(), Certificate { exits: 2 });
                assert_eq!(*residual.code(), 7);
            }
            Either::Left(_) => panic!("a residual with exits classified as exact"),
        }
    }

    #[test]
    fn the_jones_census_sums_the_exiting_lists_only() {
        let mut installed = Installed::default();
        installed.install(&Residual::classify((), Vec::new()));
        installed.install(&Residual::classify((), vec![ResidualExit::new(ExitClass::Guard); 3]));
        installed.install(&Residual::classify((), vec![ResidualExit::new(ExitClass::Miss)]));
        assert_eq!(installed.jones_count(), 4);
        assert_eq!(installed.exact_count(), 1);
        assert_eq!(installed.exiting_count(), 2);
    }
}
