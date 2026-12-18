//! Place read-only sections from Start-ranked libc members in an early linker section.
//!
//! The generated script inserts `.quench.early` before the stationary `.gcc_except_table`
//! anchor, then inserts projected `.rodata` after `.eh_frame`. The two anchors keep the
//! early constants before remaining rodata. Ownership comes from each map row, so only libc
//! members with code ranked in Start contribute selectors.

use super::{Band, Input, PhaseBounds};
use std::collections::HashSet;

/// Emit archive-member selectors for libc members with a `.text` input ranked in Start.
///
/// `code` must be the `code_ranks` result for these exact inputs and the supplied ranks
/// must come from the full linked ELF. Sections are emitted in first code-input order;
/// duplicate members collapse to one selector. Only safe literal member basenames are
/// accepted, and only `.rodata`/`.rodata.*` input sections are selected.
pub(super) fn early_owners(
    inputs: &[Input<'_>],
    code: &[Option<u64>],
    bounds: PhaseBounds,
) -> String {
    assert_eq!(inputs.len(), code.len(), "code ranks must align with map inputs");
    let mut seen = HashSet::new();
    let mut clauses = Vec::new();
    for (input, rank) in inputs.iter().zip(code) {
        let starts_early = input.name.starts_with(".text")
            && rank.is_some_and(|rank| bounds.band(rank) == Band::Start);
        if !starts_early {
            continue;
        }
        let Some(owner) = input.early_owner else {
            continue;
        };
        if seen.insert(owner) {
            clauses.push(owner.selector());
        }
    }
    clauses.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> PhaseBounds {
        PhaseBounds { start: Some(10), run: 20, compile: 30, boot: 40 }
    }

    #[test]
    fn selects_unique_validated_libc_members_ranked_in_start() {
        let map = "\
          2673c0           2673c0      a8e    32         /usr/lib/libc.a(libc-start.o):(.text)\n\
          2167a0           2167a0      6a8    32         /usr/lib/libc.a(libc-start.o):(.rodata)\n\
          267c50           267c50       60    16         /usr/lib/libc.a(dl-tunables.o):(.text)\n\
          216e48           216e48       30     8         /usr/lib/libc.a(dl-tunables.o):(.rodata)\n\
          267cb0           267cb0       60    16         /usr/lib/libpthread.a(other.o):(.text)\n";
        let inputs: Vec<_> = map.lines().filter_map(super::super::map_row).collect();
        let code = [Some(1), None, Some(12), None, Some(1)];
        assert_eq!(
            early_owners(&inputs, &code, bounds()),
            "*libc.a:libc-start.o(.rodata .rodata.*)"
        );
    }

    #[test]
    fn rejects_unsafe_member_and_non_text_rank() {
        let map = "\
          2673c0           2673c0      a8e    32         /usr/lib/libc.a(bad)member.o):(.text)\n\
          2167a0           2167a0      6a8    32         /usr/lib/libc.a(data.o):(.rodata)\n";
        let inputs: Vec<_> = map.lines().filter_map(super::super::map_row).collect();
        assert_eq!(early_owners(&inputs, &[Some(1), Some(1)], bounds()), "");
    }

    #[test]
    fn duplicate_start_text_sections_emit_one_member_selector() {
        let map = "\
          2673c0           2673c0      a8e    32         /usr/lib/libc.a(libc-start.o):(.text.first)\n\
          267c50           267c50       60    16         /usr/lib/libc.a(libc-start.o):(.text.second)\n";
        let inputs: Vec<_> = map.lines().filter_map(super::super::map_row).collect();
        assert_eq!(
            early_owners(&inputs, &[Some(1), Some(2)], bounds()),
            "*libc.a:libc-start.o(.rodata .rodata.*)"
        );
    }

    #[test]
    fn no_start_marker_and_empty_member_emit_no_selector() {
        let map = "\
          2673c0           2673c0      a8e    32         /usr/lib/libc.a():(.text)\n";
        let inputs: Vec<_> = map.lines().filter_map(super::super::map_row).collect();
        let no_start = PhaseBounds { start: None, ..bounds() };
        assert_eq!(early_owners(&inputs, &[Some(1)], no_start), "");
        assert_eq!(early_owners(&inputs, &[Some(1)], bounds()), "");
    }
}
