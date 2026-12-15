//! Residuals by their exits. A residual's type says whether it keeps any run-time exit: `Residual<Exact>` keeps none
//! (`Exact` is zero-sized), `Residual<Exiting>` keeps a non-empty list of them, each with the fact it drops
//! (`call_facts::Forget`). `Residual::classify` is the only way to a residual from its planned exits, so a residual
//! with an exit cannot be typed `Exact`. The Jones census is the number of exits the installed `Exiting` residuals keep,
//! read from their lists and never from trace lines.

use crate::call_facts::Forget;
use std::cell::Cell;
use std::rc::Rc;

mod sealed {
    pub trait Sealed {}
}

/// What a residual's type records of its exits: `Exact` or `Exiting`. Sealed, so the census has these two cases only.
pub trait Exits: sealed::Sealed {
    /// The exit census this type derives: none for `Exact`, the list's length for `Exiting`.
    fn census(&self) -> Certificate;
}

/// The exit census of one residual, derived from its type (`Exits::census`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Certificate {
    /// The run-time exit edges the residual keeps.
    pub exits: usize,
}

impl Certificate {
    /// The certificate of a residual that keeps no exit: a quickened row, a field stub, a specialization. Its census adds nothing.
    pub const fn exact() -> Self {
        Self { exits: 0 }
    }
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
        Certificate::exact()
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

/// A residual certified Jones-optimal: it keeps no exit. Only `Residual::classify` makes one.
pub type JonesOptimal<C = ()> = Residual<Exact, C>;

impl<X: Exits, C> Residual<X, C> {
    pub fn code(&self) -> &C {
        &self.code
    }

    pub fn certificate(&self) -> Certificate {
        self.exits.census()
    }
}

impl<X: Exits, C: AsRef<T>, T: ?Sized> AsRef<T> for Residual<X, C> {
    fn as_ref(&self) -> &T {
        self.code.as_ref()
    }
}

impl<C> Residual<Exact, C> {
    /// Classifies a residual of `code` by its planned exits: none makes it `Exact` (Jones-optimal), any makes it `Exiting`.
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

impl<X: Exits, Y: Exits, C> Either<Residual<X, C>, Residual<Y, C>> {
    /// The certificate of the classified residual, whichever side it classified to.
    pub fn certificate(&self) -> Certificate {
        match self {
            Self::Left(residual) => residual.certificate(),
            Self::Right(residual) => residual.certificate(),
        }
    }
}

/// The Jones census of the installed residuals: the exit edges the installed `Exiting` residuals keep. A residual holds
/// a `CensusLease` for its certificate while it is installed, so the sum is over installed residuals only: a retired or
/// dropped residual's lease releases its exits, and no caller counts or uncounts by hand. Clones share one count.
#[derive(Clone, Debug, Default)]
pub struct Installed {
    jones: Rc<Cell<usize>>,
}

impl Installed {
    /// Counts `certificate`'s exits in the census, and gives the lease that uncounts them when it drops. This is the
    /// only way to make a lease. An `Exact` certificate has no exits and adds nothing.
    pub fn add(&self, certificate: Certificate) -> CensusLease {
        self.jones.set(self.jones.get() + certificate.exits);
        CensusLease { census: self.clone(), certificate }
    }

    /// The Jones census: the exit edges the installed `Exiting` residuals keep.
    pub fn jones_count(&self) -> usize {
        self.jones.get()
    }
}

/// The exits of one installed certificate, counted in an `Installed` census. Linear: it releases them once, when it
/// drops. Each lease subtracts exactly what its `add` added, and the census holds every live lease's exits, so the
/// subtraction cannot underflow.
#[derive(Debug)]
pub struct CensusLease {
    census: Installed,
    certificate: Certificate,
}

impl Drop for CensusLease {
    fn drop(&mut self) {
        self.census.jones.set(self.census.jones.get() - self.certificate.exits);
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
    fn the_jones_census_sums_the_added_exits_and_releases_them() {
        let census = |exits: Vec<ResidualExit>| match Residual::classify((), exits) {
            Either::Left(residual) => residual.certificate(),
            Either::Right(residual) => residual.certificate(),
        };
        let installed = Installed::default();
        let _none = installed.add(census(Vec::new()));
        let _three = installed.add(census(vec![ResidualExit::new(ExitClass::Guard); 3]));
        let miss = installed.add(census(vec![ResidualExit::new(ExitClass::Miss)]));
        assert_eq!(installed.jones_count(), 4);
        drop(miss);
        assert_eq!(installed.jones_count(), 3);
    }
}
