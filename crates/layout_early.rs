//! Place read-only sections from Start-ranked libc members in an early linker section.
//!
//! The generated script inserts `.quench.early` before the stationary `.gcc_except_table`
//! anchor, then inserts projected `.rodata` after `.eh_frame`. The two anchors keep the
//! early constants before remaining rodata. Ownership comes from each map row, so only libc
//! members with code ranked in Start contribute selectors.

use super::selector::{LibcMember, Region, SectionOwner};
use super::{Band, Input, PhaseBounds};
use std::collections::{HashMap, HashSet};

const EARLY_CTYPE_MEMBERS: [&str; 3] = ["lc-ctype.o", "C-ctype.o", "ctype-info.o"];
const EARLY_LIBC_RODATA_LIMIT: u64 = 16 * 1024;

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct EarlySelectors {
    pub(super) text: String,
    pub(super) rodata: String,
    pub(super) relro: String,
}

fn libc_section_totals<'a>(
    inputs: &[Input<'a>],
) -> (HashMap<LibcMember<'a>, u64>, HashSet<LibcMember<'a>>, Vec<LibcMember<'a>>) {
    let mut rodata_bytes: HashMap<LibcMember<'a>, u64> = HashMap::new();
    let mut has_relro = HashSet::new();
    let mut ctype_members = Vec::new();
    for input in inputs {
        let Some(member) = input.owner.and_then(SectionOwner::libc_member) else {
            continue;
        };
        match Region::of(input.name) {
            Some(Region::Constant) => {
                *rodata_bytes.entry(member).or_default() += input.size;
            }
            Some(Region::Relocated) => {
                has_relro.insert(member);
                if EARLY_CTYPE_MEMBERS.contains(&member.member_name()) && !ctype_members.contains(&member) {
                    ctype_members.push(member);
                }
            }
            None => {}
        }
    }
    (rodata_bytes, has_relro, ctype_members)
}

fn start_libc_member<'a>(
    input: &Input<'a>,
    rank: Option<u64>,
    bounds: PhaseBounds,
) -> Option<(u64, LibcMember<'a>)> {
    let rank = rank.filter(|&r| input.name.starts_with(".text") && bounds.band(r) == Band::Start)?;
    input.owner.and_then(SectionOwner::libc_member).map(|member| (rank, member))
}

fn ranked_start_members<'a>(
    inputs: &[Input<'a>],
    code: &[Option<u64>],
    bounds: PhaseBounds,
) -> Vec<LibcMember<'a>> {
    let mut ranked: Vec<(u64, usize, LibcMember<'a>)> = inputs
        .iter()
        .zip(code)
        .enumerate()
        .filter_map(|(idx, (input, &rank))| {
            start_libc_member(input, rank, bounds).map(|(r, member)| (r, idx, member))
        })
        .collect();
    ranked.sort_unstable_by_key(|&(rank, idx, _)| (rank, idx));
    ranked.into_iter().map(|(_, _, member)| member).collect()
}

/// Emit archive-member selectors for libc members with a `.text` input ranked in Start, plus
/// early libc locale RELRO tables.
pub(super) fn early_owners(
    inputs: &[Input<'_>],
    code: &[Option<u64>],
    bounds: PhaseBounds,
) -> EarlySelectors {
    assert_eq!(inputs.len(), code.len(), "code ranks must align with map inputs");
    let (rodata_bytes, has_relro, ctype_members) = libc_section_totals(inputs);
    let (mut seen_text, mut seen_ro, mut seen_relro) =
        (HashSet::new(), HashSet::new(), HashSet::new());
    let (mut text_clauses, mut ro_clauses, mut relro_clauses) = (Vec::new(), Vec::new(), Vec::new());
    for member in ranked_start_members(inputs, code, bounds) {
        if seen_text.insert(member) {
            text_clauses.push(member.text_selector());
        }
        if rodata_bytes.get(&member).copied().unwrap_or(0) < EARLY_LIBC_RODATA_LIMIT
            && seen_ro.insert(member)
        {
            ro_clauses.push(member.selector());
        }
        if has_relro.contains(&member) && seen_relro.insert(member) {
            relro_clauses.push(member.relro_selector());
        }
    }
    for member in ctype_members {
        if seen_relro.insert(member) {
            relro_clauses.push(member.relro_selector());
        }
    }
    EarlySelectors {
        text: text_clauses.join("\n"),
        rodata: ro_clauses.join("\n"),
        relro: relro_clauses.join("\n"),
    }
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
            EarlySelectors {
                text: "*libc.a:libc-start.o(.text .text.*)".to_owned(),
                rodata: "*libc.a:libc-start.o(.rodata .rodata.*)".to_owned(),
                relro: String::new(),
            }
        );
    }

    #[test]
    fn excludes_oversized_libc_rodata_and_packs_early_relro_and_ctype() {
        let map = "\
          2673c0           2673c0      a8e    32         /usr/lib/libc.a(huge.o):(.text)\n\
          2167a0           2167a0    10000    32         /usr/lib/libc.a(huge.o):(.rodata)\n\
          267c50           267c50       60    16         /usr/lib/libc.a(huge.o):(.data.rel.ro)\n\
          268000           268000       80     8         /usr/lib/libc.a(lc-ctype.o):(.data.rel.ro)\n";
        let inputs: Vec<_> = map.lines().filter_map(super::super::map_row).collect();
        let code = [Some(1), None, None, None];
        assert_eq!(
            early_owners(&inputs, &code, bounds()),
            EarlySelectors {
                text: "*libc.a:huge.o(.text .text.*)".to_owned(),
                rodata: String::new(),
                relro: "*libc.a:huge.o(.data.rel.ro .data.rel.ro.*)\n*libc.a:lc-ctype.o(.data.rel.ro .data.rel.ro.*)".to_owned(),
            }
        );
    }

    #[test]
    fn rejects_unsafe_member_and_non_text_rank() {
        let map = "\
          2673c0           2673c0      a8e    32         /usr/lib/libc.a(bad)member.o):(.text)\n\
          2167a0           2167a0      6a8    32         /usr/lib/libc.a(data.o):(.rodata)\n";
        let inputs: Vec<_> = map.lines().filter_map(super::super::map_row).collect();
        assert_eq!(early_owners(&inputs, &[Some(1), Some(1)], bounds()), EarlySelectors::default());
    }

    #[test]
    fn duplicate_start_text_sections_emit_one_member_selector() {
        let map = "\
          2673c0           2673c0      a8e    32         /usr/lib/libc.a(libc-start.o):(.text.first)\n\
          267c50           267c50       60    16         /usr/lib/libc.a(libc-start.o):(.text.second)\n";
        let inputs: Vec<_> = map.lines().filter_map(super::super::map_row).collect();
        assert_eq!(
            early_owners(&inputs, &[Some(1), Some(2)], bounds()).rodata,
            "*libc.a:libc-start.o(.rodata .rodata.*)"
        );
    }

    #[test]
    fn no_start_marker_and_empty_member_emit_no_selector() {
        let map = "\
          2673c0           2673c0      a8e    32         /usr/lib/libc.a():(.text)\n";
        let inputs: Vec<_> = map.lines().filter_map(super::super::map_row).collect();
        let no_start = PhaseBounds { start: None, ..bounds() };
        assert_eq!(early_owners(&inputs, &[Some(1)], no_start), EarlySelectors::default());
        assert_eq!(early_owners(&inputs, &[Some(1)], bounds()), EarlySelectors::default());
    }
}
