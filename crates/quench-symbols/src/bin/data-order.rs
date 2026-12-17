//! Project a stream of Lackey data accesses onto lld input sections. Only
//! immutable data moves. The linker still assigns permissions and segments,
//! and a missing input section in a later build simply matches nothing.

use std::{
    collections::BTreeSet,
    env,
    fs::File,
    io::{self, BufRead, BufReader, Write},
};

/// A relocated constant belongs in RELRO even on a fixed-address link.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Region {
    Relocated,
    Constant,
}

impl Region {
    // Claim RELRO before the longer constant list, so lld can skip those inputs.
    const ALL: [Self; 2] = [Self::Relocated, Self::Constant];

    fn name(self) -> &'static str {
        match self {
            Self::Constant => ".rodata",
            Self::Relocated => ".data.rel.ro",
        }
    }
}

struct Section {
    region: Region,
    name: String,
    size: u64,
}

/// Accept only literal names of immutable input sections.
fn selector(name: &str) -> Option<Region> {
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
    {
        return None;
    }
    Region::ALL.into_iter().find(|r| {
        name.strip_prefix(r.name())
            .is_some_and(|s| s.starts_with('.') && s.len() > 1)
    })
}

/// LLVM appends a per-link numeric promotion suffix. Retain the entire
/// constant identity, including the crate or anonymous hash and local index.
/// Only a previously rendered profile can contain the suffix pattern.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Entry<'a> {
    Exact(&'a str),
    Promoted(&'a str),
    Boundary(&'a str),
}

impl<'a> Entry<'a> {
    fn input(name: &'a str) -> Self {
        match name.rsplit_once(".llvm.") {
            Some((base, id))
                if selector(base).is_some()
                    && !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_digit()) =>
            {
                Self::Promoted(base)
            }
            _ => Self::Exact(name),
        }
    }

    fn profile(name: &'a str) -> Option<(Region, Self)> {
        if let Some(base) = name.strip_suffix(".llvm.*") {
            return Some((selector(base)?, Self::Promoted(base)));
        }
        Some((selector(name)?, Self::input(name)))
    }
}

/// lld map rows are VMA, LMA, size, alignment and archive(member):(section).
/// The linker's own merged string and constant pools have no input selector.
fn input(line: &str) -> Option<(u64, Section)> {
    let (prefix, name) = line.strip_suffix(')')?.rsplit_once(":(")?;
    if prefix.ends_with("<internal>") {
        return None;
    }
    let region = selector(name)?;
    let mut columns = prefix.split_ascii_whitespace();
    let start = quench_symbols::hex(columns.next()?)?;
    let size = quench_symbols::hex(columns.nth(1)?)?;
    (size != 0).then(|| {
        (
            start,
            Section {
                region,
                name: name.to_owned(),
                size,
            },
        )
    })
}

/// Lackey emits a space before data operations and none before instructions.
fn access_range(line: &str) -> Option<(u64, u64)> {
    let access = line
        .strip_prefix(" L ")
        .or_else(|| line.strip_prefix(" M "))?;
    let (address, length) = access.split_once(',')?;
    let first = quench_symbols::hex(address)?;
    let offset = length.parse::<u64>().ok()?.checked_sub(1)?;
    Some((first, first.checked_add(offset)?))
}

fn order(
    map: impl BufRead,
    trace: impl BufRead,
    prefix: &str,
    extra: &str,
    output: impl Write,
) -> io::Result<()> {
    let sections = read_sections(map)?;
    let boundaries = Region::ALL.map(|region| format!("/* standalone {} */", region.name()));
    let mut groups = Region::ALL.map(|_| Vec::<Entry<'_>>::new());
    let mut seen = BTreeSet::new();
    if !prefix.is_empty() {
        seed_prefix(prefix, &boundaries, &mut groups, &mut seen)?;
    }
    let mut observed = Region::ALL.map(|_| false);
    observe_trace(trace, &sections, &mut groups, &mut seen, &mut observed)?;
    // Large tables and embedded images can separate two hot constants by
    // megabytes. Preserve first touch within each size class and leave the
    // already trained prefix of a standalone refresh in place.
    pack_small_sections(&sections, &mut groups);
    // A combined-only refresh supplies the previous composite as the tail.
    // Restore its two boundaries after the new observations. The shared set
    // then appends only selectors confined to the standalone or host image.
    if prefix.is_empty()
        && extra
            .lines()
            .any(|line| boundaries.iter().any(|b| b == line))
    {
        seed_prefix(extra, &boundaries, &mut groups, &mut seen)?;
    }
    append_extra(extra, &mut groups, &mut seen);
    write_script(output, &groups, &observed)
}

/// The target of this script is x86-64 Linux with 4 KiB base pages.
const PAGE_BYTES: u64 = 4096;

fn pack_small_sections(sections: &[(u64, Section)], groups: &mut [Vec<Entry<'_>>]) {
    let large: BTreeSet<_> = sections
        .iter()
        .filter(|(_, section)| section.size >= PAGE_BYTES)
        .map(|(_, section)| Entry::input(&section.name))
        .collect();
    for entries in groups {
        let start = entries
            .iter()
            .rposition(|entry| matches!(entry, Entry::Boundary(_)))
            .map_or(0, |index| index + 1);
        entries[start..].sort_by_key(|entry| large.contains(entry));
    }
}

/// Appends immutable input selectors from an independently trained script.
fn append_extra<'a>(extra: &'a str, groups: &mut [Vec<Entry<'a>>], seen: &mut BTreeSet<Entry<'a>>) {
    for name in extra.lines() {
        if let Some((region, name)) = Entry::profile(name)
            && seen.insert(name)
        {
            groups[region as usize].push(name);
        }
    }
}

/// The input sections of a link map, by base address.
fn read_sections(map: impl BufRead) -> io::Result<Vec<(u64, Section)>> {
    let mut sections = Vec::new();
    for row in map.lines() {
        if let Some((base, section)) = input(&row?) {
            sections.push((base, section));
        }
    }
    sections.sort_by_key(|&(base, _)| base);
    Ok(sections)
}

/// A composite script may be reused as the prefix of a standalone refresh.
/// Only the combined binary's part survives, in the original order.
fn seed_prefix<'a>(
    prefix: &'a str,
    boundaries: &'a [String],
    groups: &mut [Vec<Entry<'a>>],
    seen: &mut BTreeSet<Entry<'a>>,
) -> io::Result<()> {
    let mut marked = 0;
    for region in Region::ALL {
        let end = &boundaries[region as usize];
        for name in prefix.lines() {
            if name == end {
                marked += 1;
                break;
            }
            if let Some((found, name)) = Entry::profile(name)
                && found == region
                && seen.insert(name)
            {
                groups[region as usize].push(name);
            }
        }
        groups[region as usize].push(Entry::Boundary(end));
    }
    if marked != 0 && marked != Region::ALL.len() {
        return Err(io::Error::other("incomplete data layout prefix"));
    }
    Ok(())
}

struct Pending<'a> {
    through: u64,
    bytes: std::ops::RangeInclusive<u64>,
    section: Option<&'a Section>,
}

/// Adds every input section touched by a load, once, to its region.
fn observe_trace<'a>(
    mut trace: impl BufRead,
    sections: &'a [(u64, Section)],
    groups: &mut [Vec<Entry<'a>>],
    seen: &mut BTreeSet<Entry<'a>>,
    observed: &mut [bool],
) -> io::Result<()> {
    // A load can cross padding or several adjacent sections. Prefix maxima
    // keep the first possible overlap searchable even for aliased map rows.
    let mut through = 0;
    let mut pending: Vec<_> = sections
        .iter()
        .map(|(base, section)| {
            let last = base.saturating_add(section.size - 1);
            through = through.max(last);
            Pending {
                through,
                bytes: *base..=last,
                section: Some(section),
            }
        })
        .collect();
    // The stream includes every instruction. Reuse one buffer and skip
    // loads outside the image before searching the sorted section ranges.
    let Some((lowest, _)) = sections.first() else {
        return Ok(());
    };
    let mut line = String::new();
    loop {
        line.clear();
        if trace.read_line(&mut line)? == 0 {
            break;
        }
        let Some((first, last)) = access_range(line.trim_end_matches(['\r', '\n'])) else {
            continue;
        };
        if first > through || last < *lowest {
            continue;
        }
        let start = pending.partition_point(|row| row.through < first);
        for row in &mut pending[start..] {
            if *row.bytes.start() > last {
                break;
            }
            if *row.bytes.end() >= first
                && let Some(section) = row.section.take()
            {
                let index = section.region as usize;
                observed[index] = true;
                let entry = Entry::input(&section.name);
                if seen.insert(entry) {
                    groups[index].push(entry);
                }
            }
        }
    }
    Ok(())
}

// lld keeps input order within a wildcard. Bound that reordering without a
// separate scan of the input sections for every constant.
const SELECTORS_PER_GROUP: usize = 16;

fn write_selectors(mut output: impl Write, entries: &[Entry<'_>]) -> io::Result<()> {
    let mut used = 0;
    for entry in entries {
        // The standalone boundary is a comment, even at the end of a full group.
        if !matches!(entry, Entry::Boundary(_)) {
            if used == SELECTORS_PER_GROUP {
                writeln!(output, ") *(")?;
                used = 0;
            }
            used += 1;
        }
        match entry {
            Entry::Exact(name) | Entry::Boundary(name) => writeln!(output, "{name}")?,
            Entry::Promoted(base) => writeln!(output, "{base}.llvm.*")?,
        }
    }
    Ok(())
}

/// Writes the OVERWRITE_SECTIONS script, failing on a region the trace never touched.
fn write_script(
    mut output: impl Write,
    groups: &[Vec<Entry<'_>>],
    observed: &[bool],
) -> io::Result<()> {
    writeln!(output, "OVERWRITE_SECTIONS {{")?;
    // lld skips assigned inputs before testing the data selectors. Claim code
    // first and keep the executable sections in their default relative order.
    writeln!(output, ".text : {{ *(.text .text.*) }}")?;
    for name in [".init", ".fini", ".plt"] {
        writeln!(output, "{name} : {{ *({name}) }}")?;
    }
    for region in Region::ALL {
        let entries = &groups[region as usize];
        if !observed[region as usize] {
            return Err(io::Error::other(format!(
                "no profile for {}",
                region.name()
            )));
        }
        let name = region.name();
        writeln!(output, "{name} : {{ *(")?;
        write_selectors(&mut output, entries)?;
        writeln!(output, ") *({name} {name}.*) }}")?;
    }
    writeln!(output, "}}")
}

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let usage = || io::Error::other("usage: data-order LINK_MAP [PREFIX.ld [EXTRA.ld]] < TRACE");
    let path = args.next().ok_or_else(usage)?;
    let mut script = || {
        args.next()
            .map(std::fs::read_to_string)
            .transpose()
            .map(Option::unwrap_or_default)
    };
    let (prefix, extra) = (script()?, script()?);
    if args.next().is_some() {
        return Err(usage());
    }
    order(
        BufReader::new(File::open(path)?),
        io::stdin().lock(),
        &prefix,
        &extra,
        io::stdout().lock(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promotion_is_stable_across_links_and_retraining() {
        let map = b"10 10 4 1 a:(.rodata.anon.ab.4.llvm.81)\n20 20 4 1 b:(.data.rel.ro.f.llvm.6)\n";
        let trace = b" L 19,1\n L 10,1\n L 10,1\n L 20,1\n";
        let extra = ".rodata.anon.ab.4.llvm.99\n.rodata.anon.ab.5.llvm.81\n";
        let render = |prefix: &str| {
            let mut out = Vec::new();
            order(map.as_slice(), trace.as_slice(), prefix, extra, &mut out).unwrap();
            String::from_utf8(out).unwrap()
        };
        let script = render(".rodata.anon.ab.4.llvm.17");
        assert_eq!(script.matches(".rodata.anon.ab.4.llvm.*").count(), 1);
        assert!(script.contains(".rodata.anon.ab.5.llvm.*"));
        assert!(script.contains(".data.rel.ro.f.llvm.*"));
        assert_eq!(render(&script), script);
    }

    #[test]
    fn only_the_generated_promotion_suffix_can_be_a_pattern() {
        assert!(input("10 10 8 1 a:(.rodata.f.llvm.*)").is_none());
        for name in [
            ".rodata.*.llvm.*",
            ".data.f.llvm.*",
            ".rodata.f.llvm.*)",
            ".rodata.llvm.*",
        ] {
            assert!(Entry::profile(name).is_none());
        }
        for name in [
            ".rodata.f.llvm.",
            ".rodata.f.llvm.12a",
            ".rodata.llvm.17",
            ".rodata.f.llvm.3.extra",
        ] {
            assert!(matches!(Entry::input(name), Entry::Exact(_)));
        }
    }

    #[test]
    fn a_full_group_ends_only_when_another_selector_follows() {
        let mut entries = vec![Entry::Exact(".rodata.first"); SELECTORS_PER_GROUP];
        entries.push(Entry::Boundary("/* standalone .rodata */"));
        let render = |entries: &[Entry<'_>]| {
            let mut output = Vec::new();
            write_selectors(&mut output, entries).unwrap();
            String::from_utf8(output).unwrap()
        };
        let prefix = render(&entries);
        assert!(!prefix.contains(") *("));
        entries.push(Entry::Exact(".rodata.next"));
        assert_eq!(render(&entries), format!("{prefix}) *(\n.rodata.next\n"));
    }

    #[test]
    fn multi_byte_loads_cover_padding_aliases_and_adjacent_sections_once() {
        let map = b"10 10 6 1 a:(.rodata.a)
11 11 1 1 b:(.rodata.b)
16 16 2 1 c:(.rodata.c)
18 18 4 1 d:(.data.rel.ro.d)
1c 1c 2 1 e:(.rodata.e)";
        let trace = b" L 13,1\n M f,13\n L 10,6\n L 1c,0\n";
        let mut out = Vec::new();
        order(map.as_slice(), trace.as_slice(), "", "", &mut out).unwrap();
        let script = String::from_utf8(out).unwrap();
        assert!(script.contains(".rodata.a\n.rodata.b\n.rodata.c\n"));
        assert_eq!(script.matches(".rodata.a").count(), 1);
        assert!(!script.contains(".rodata.e"));
        assert_eq!(access_range(" L ffffffffffffffff,2"), None);
    }

    #[test]
    fn first_touch_within_each_region() {
        let map =
            b"10 10 4 1 a:(.rodata.a)\n20 20 c 1 b:(.rodata.b)\n30 30 8 8 c:(.data.rel.ro.c)\n";
        let trace = b"I  10,1\n L 14,1\n L 30,1\n L 2b,1\n M 11,1\n L 20,1\n";
        let mut script = Vec::new();
        order(&map[..], &trace[..], "", "", &mut script).unwrap();
        let text = String::from_utf8(script).unwrap();
        let sections: Vec<_> = text
            .lines()
            .filter_map(|line| line.split_once(" : ").map(|(name, _)| name))
            .collect();
        assert_eq!(
            sections,
            [".text", ".init", ".fini", ".plt", ".data.rel.ro", ".rodata"]
        );
        assert!(text.contains("*(\n.rodata.b\n.rodata.a\n)"));
        assert!(text.contains(".data.rel.ro : { *(\n.data.rel.ro.c\n)"));
    }

    #[test]
    fn combine_by_section_without_replaying_addresses_or_script_directives() {
        let map = b"10 10 4 1 a:(.rodata.a)\n20 20 4 1 b:(.data.rel.ro.b)\n";
        let trace = b" L 10,1\n L 20,1\n";
        let prefix = ".rodata.first\n.rodata.*\n.data.mutable\n.data.rel.ro.b\n";
        let mut script = Vec::new();
        order(&map[..], &trace[..], prefix, "", &mut script).unwrap();
        let text = String::from_utf8(script).unwrap();
        assert!(text.contains("*(\n.rodata.first\n/* standalone .rodata */\n.rodata.a\n)"));
        assert_eq!(text.matches(".data.rel.ro.b").count(), 1);
        assert!(!text.contains(".data.mutable"));
    }

    #[test]
    fn append_extra_exact_selectors_after_trace_and_deduplicate() {
        let map = b"10 10 4 1 a:(.rodata.a)\n20 20 4 1 b:(.data.rel.ro.b)\n";
        let trace = b" L 10,1\n L 20,1\n";
        let extra = ".rodata.extra\n.data.rel.ro.b\n.rodata.*\n.data.mutable\n/* comment */\n";
        let mut out = Vec::new();
        order(map.as_slice(), trace.as_slice(), "", extra, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("*(\n.data.rel.ro.b\n)"));
        assert!(text.contains("*(\n.rodata.a\n.rodata.extra\n)"));
        assert_eq!(text.matches(".data.rel.ro.b").count(), 1);
        assert!(!text.lines().any(|line| line == ".rodata.*"));
        assert!(!text.contains(".data.mutable"));
    }

    #[test]
    fn refreshing_replaces_only_the_standalone_tail() {
        let trace = b" L 10,1\n L 20,1\n";
        let render = |name: &str, prefix: &str| {
            let map = format!("10 10 4 1 a:(.rodata.{name})\n20 20 4 1 b:(.data.rel.ro.{name})\n");
            let mut out = Vec::new();
            order(map.as_bytes(), &trace[..], prefix, "", &mut out).unwrap();
            String::from_utf8(out).unwrap()
        };
        let combined = render("both", "");
        let first = render("old", &combined);
        let updated = render("new", &first);
        assert_eq!(updated, render("new", &combined));
        assert_eq!(updated, render("new", &updated));
        assert_eq!(updated.matches(".both").count(), 2);
        assert_eq!(updated.matches(".new").count(), 2);
        assert!(!updated.contains(".old"));
    }

    #[test]
    fn page_sized_sections_follow_small_constants_without_crossing_the_boundary() {
        let map = b"10 10 1000 1 a:(.rodata.large)\n1010 1010 4 1 b:(.rodata.b)\n\
                    1020 1020 4 1 c:(.rodata.c)\n1030 1030 8 1 d:(.data.rel.ro.d)\n";
        let trace = b" L 10,1\n L 1020,1\n L 1030,1\n L 1010,1\n";
        let mut out = Vec::new();
        order(&map[..], &trace[..], ".rodata.first\n", "", &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains(
            ".rodata.first\n/* standalone .rodata */\n.rodata.c\n.rodata.b\n.rodata.large"
        ));
    }

    #[test]
    fn combined_refresh_preserves_other_images_and_promotes_shared_entries() {
        let map = b"10 10 4 1 a:(.rodata.shared)\n20 20 4 1 b:(.data.rel.ro.new)\n";
        let trace = b" L 10,1\n L 20,1\n";
        let old = ".rodata.other\n/* standalone .rodata */\n.rodata.shared\n.rodata.host\n\
                   .data.rel.ro.old\n/* standalone .data.rel.ro */\n.data.rel.ro.lua\n";
        let mut out = Vec::new();
        order(&map[..], &trace[..], "", old, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(
            text.contains(".rodata.shared\n.rodata.other\n/* standalone .rodata */\n.rodata.host")
        );
        assert!(text.contains(
            ".data.rel.ro.new\n.data.rel.ro.old\n/* standalone .data.rel.ro */\n.data.rel.ro.lua"
        ));
        assert_eq!(text.matches(".rodata.shared").count(), 1);
    }

    #[test]
    fn incomplete_prefix_does_not_publish_a_mixed_layout() {
        let map = b"10 10 4 1 a:(.rodata.a)\n20 20 4 1 b:(.data.rel.ro.b)\n";
        let mut out = Vec::new();
        let trace = b" L 10,1\n L 20,1\n";
        assert!(
            order(
                &map[..],
                &trace[..],
                "/* standalone .rodata */",
                "",
                &mut out
            )
            .is_err()
        );
        assert!(out.is_empty());
    }

    #[test]
    fn ignore_merged_pools_and_unsafe_selectors() {
        for source in [
            "<internal>:(.rodata.cst8)",
            "a:(.rodata.*)",
            "a:(.data.mutable)",
            "a:(.text.x)",
        ] {
            assert!(input(&format!("10 10 8 1 {source}")).is_none());
        }
        assert!(
            order(
                io::empty(),
                io::empty(),
                ".rodata.a\n.data.rel.ro.c",
                "",
                io::sink()
            )
            .is_err()
        );
    }
}
