//! Staged coverage tests: layout.

use super::*;

#[test]
fn staged_coverage_layout_decodes_outside_staged_only_shrink() {
    for (file, source, allowed) in LAYOUT_DECODES {
        let found: usize = LAYOUT_TOKENS
            .iter()
            .map(|token| source.matches(token).count())
            .sum();
        assert!(
            found <= *allowed,
            "{file} decodes object or narrow layouts {found} times (allowed {allowed}): route the read through `staged`"
        );
        assert!(
            found >= *allowed,
            "{file} now decodes layouts {found} times, below {allowed}: lower its allowance in LAYOUT_DECODES"
        );
    }
}
