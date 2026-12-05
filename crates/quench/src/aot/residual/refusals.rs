//! The refusals a residual build names: a run only needs to know that the engine takes the script, so its build
//! ends at the first; a compile names every blocker at once (R-cb).

use super::kinds::FunctionKinds;

/// How many of a program's refusals its build names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Census {
    First,
    Every,
}

std::thread_local! {
    /// The census of the build under way (`Census::begin`).
    static CENSUS: std::cell::Cell<Census> = const { std::cell::Cell::new(Census::Every) };
}

impl Census {
    /// Makes this the census of the build that starts.
    pub(super) fn begin(self) {
        CENSUS.with(|cell| cell.set(self));
    }
}

/// The refusals one solve or emission met, each naming its place.
#[derive(Default)]
pub(super) struct Refusals(Vec<String>);

impl Refusals {
    /// Records `refusal`, or, where the build names only the first (`Census::First`), ends the build with it.
    pub(super) fn add(&mut self, refusal: String) -> Result<(), String> {
        match CENSUS.with(std::cell::Cell::get) {
            Census::First => Err(refusal),
            Census::Every => {
                self.0.push(refusal);
                Ok(())
            }
        }
    }

    /// The build's refusal naming each of them, if any.
    pub(super) fn verdict(self) -> Result<(), String> {
        match self.0.is_empty() {
            true => Ok(()),
            false => Err(self.0.join("; ")),
        }
    }
}

impl From<Refusals> for Vec<String> {
    fn from(refusals: Refusals) -> Self {
        refusals.0
    }
}

/// Every refusal of the settled `functions` at once (`FunctionKinds::refusals`), so one compile names each blocker.
pub(super) fn refused(functions: &[Option<FunctionKinds>]) -> Result<(), String> {
    Refusals(functions.iter().flatten().flat_map(|kinds| kinds.refusals.iter().cloned()).collect()).verdict()
}
