//! The functions a residual analysis declines, all of them in one pass. A function whose solve declines keeps the
//! kinds it had and is not solved again; the rest of the program solves on, so the report names every function
//! outside the residual's forms at once: the to-do list a closed program needs, where a first decline named one a run.

/// The first reason each function declined for, by function index.
pub(super) struct Declines(Vec<Option<String>>);

/// The prefix a reason that already names its function starts with (`kinds::solve`'s own).
const NAMED: &str = "function ";

impl Declines {
    pub(super) fn new(functions: usize) -> Self {
        Self(vec![None; functions])
    }

    pub(super) fn declined(&self, index: usize) -> bool {
        self.0[index].is_some()
    }

    /// Records that function `index` declined for `reason`; a function keeps its first reason.
    pub(super) fn note(&mut self, index: usize, reason: String) {
        self.0[index].get_or_insert(reason);
    }

    /// Every decline, in function order, each naming its function; `Ok` where none declined.
    pub(super) fn verdict(&self) -> Result<(), String> {
        let reasons: Vec<String> = self
            .0
            .iter()
            .enumerate()
            .filter_map(|(index, reason)| reason.as_ref().map(|reason| named(index, reason)))
            .collect();
        if reasons.is_empty() {
            Ok(())
        } else {
            Err(reasons.join("; "))
        }
    }
}

fn named(index: usize, reason: &str) -> String {
    if reason.starts_with(NAMED) {
        reason.to_owned()
    } else {
        format!("{NAMED}{index}: {reason}")
    }
}

#[cfg(test)]
mod tests {
    use super::Declines;

    #[test]
    fn every_function_declines_once_in_order_and_named() {
        let mut declines = Declines::new(3);
        assert_eq!(declines.verdict(), Ok(()));
        declines.note(2, "a rest parameter".into());
        declines.note(0, "function 0 is async".into());
        declines.note(2, "a later reason".into());
        assert!(declines.declined(2) && !declines.declined(1));
        assert_eq!(
            declines.verdict(),
            Err("function 0 is async; function 2: a rest parameter".into())
        );
    }
}
