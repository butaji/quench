//! Residual counts of a compiled hot loop, the measure of execution law 4 (`quench-bench
//! --residuals`, kernels and specs in `quench-tier-corpus`).
//!
//! Under `QUENCH_TRACE=residuals` each loop the tiers compile reports one line on stderr:
//! `QUENCH_RESIDUALS tier=<tier> header=<pc> boxes=.. guards=.. spills=.. calls=.. instructions=..`
//! (b-jit adds `bytes=`). u-jit counts the CLIF of the loop's innermost blocks; b-jit counts the
//! rows of the stitched loop (`base_region/residuals.rs`).

#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::trace::Channel;

/// The categories of a count, in field order.
pub(crate) const NAMES: [&str; 5] = ["boxes", "guards", "spills", "calls", "instructions"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Residual {
    /// Stores of a value word to the register file.
    pub(crate) boxes: u32,
    /// Exits other than the loop's own test.
    pub(crate) guards: u32,
    /// Loop-variable traffic through the register file or the stack.
    pub(crate) spills: u32,
    pub(crate) calls: u32,
    pub(crate) instructions: u32,
}

impl Residual {
    pub(crate) fn counts(self) -> [u32; NAMES.len()] {
        [
            self.boxes,
            self.guards,
            self.spills,
            self.calls,
            self.instructions,
        ]
    }
}

/// Prints `residual` as one report line when the channel is on.
pub(crate) fn report(tier: &str, header: u32, residual: Residual, bytes: Option<usize>) {
    if !Channel::Residuals.on() {
        return;
    }
    let counts: Vec<String> = NAMES
        .iter()
        .zip(residual.counts())
        .map(|(name, count)| format!("{name}={count}"))
        .collect();
    let bytes = bytes
        .map(|bytes| format!(" bytes={bytes}"))
        .unwrap_or_default();
    eprintln!(
        "QUENCH_RESIDUALS tier={tier} header={header} {}{bytes}",
        counts.join(" ")
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn category_names_are_the_corpus_names() {
        assert_eq!(super::NAMES, quench_tier_corpus::residuals::CATEGORIES);
    }
}
