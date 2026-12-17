//! Attribute image references to the instruction issuing them. Every group
//! includes its own fetches and all references it issues into the image.
use super::{hex, BTreeMap, Integrity, Segment};
use std::collections::BTreeSet;

type Group<'a> = &'a str;
type Symbols<'a> = BTreeMap<usize, (usize, Group<'a>)>;

fn index<'a>(listing: &str, groups: &'a [String]) -> Symbols<'a> {
    let mut ranges = Symbols::new();
    for symbol in quench_symbols::code_symbols(listing) {
        let Some(size) = symbol.size.map(hex).filter(|&n| n != 0) else {
            continue;
        };
        let name = symbol.name.trim_start_matches('<');
        let group = groups
            .iter()
            .filter(|prefix| name.starts_with(prefix.as_str()))
            .max_by_key(|prefix| prefix.len())
            .map_or("@other", String::as_str);
        let start = hex(symbol.address);
        let end = start + size;
        let entry = ranges.entry(start).or_insert((end, group));
        if *entry != (end, group) {
            *entry = (end.max(entry.0), "@alias");
        }
    }
    ranges
}

fn owner<'a>(symbols: &Symbols<'a>, segments: &[Segment], pc: usize) -> Group<'a> {
    match symbols.range(..=pc).next_back() {
        Some((_, &(end, group))) if pc < end => group,
        _ if segments.iter().any(|s| (s.start..s.end).contains(&pc)) => "@unresolved",
        _ => "@external",
    }
}

#[derive(Default)]
struct Pages<'a>(BTreeMap<usize, BTreeSet<Group<'a>>>);

impl<'a> Pages<'a> {
    fn record(&mut self, range: std::ops::Range<usize>, page: usize, group: Group<'a>) {
        for index in range.start / page..range.end.div_ceil(page) {
            self.0.entry(index).or_default().insert(group);
        }
    }

    fn counts(&self) -> BTreeMap<Group<'a>, (usize, usize)> {
        let mut counts = BTreeMap::new();
        for users in self.0.values() {
            for &group in users {
                let (touched, exclusive) = counts.entry(group).or_default();
                *touched += 1;
                *exclusive += usize::from(users.len() == 1);
            }
        }
        counts
    }
}

pub(super) fn report(
    listing: &str,
    groups: &[String],
    main: usize,
    segments: &mut [Segment],
    page: usize,
) {
    let symbols = index(listing, groups);
    let mut pages: Vec<_> = segments.iter().map(|_| Pages::default()).collect();
    let mut input = std::io::stdin().lock();
    let mut check = Integrity::default();
    let mut line = String::new();
    let mut group = "@unresolved";
    let mut entered = false;
    while let Some((instruction, addr, size)) = check.next_reference(&mut input, &mut line) {
        if instruction {
            entered |= addr == main;
            group = owner(&symbols, segments, addr);
        }
        for (segment, users) in segments.iter_mut().zip(&mut pages) {
            if let Some(range) = segment.touch(addr, size) {
                users.record(range, page, group);
            }
        }
    }
    assert!(
        check.complete() && entered,
        "incomplete trace or missing main"
    );
    print_pages(segments, pages, page);
}

fn print_pages(segments: &[Segment], pages: Vec<Pages<'_>>, page: usize) {
    println!("segment_start,segment,owner,touched_B,exclusive_B,union_B");
    for (segment, users) in segments.iter().zip(pages) {
        let union = users.0.len() * page;
        assert_eq!(users.0.len(), segment.current.pages(page));
        for (group, (touched, exclusive)) in users.counts() {
            let name = group.replace('"', "\"\"");
            println!(
                "{:#x},{},\"{name}\",{},{},{union}",
                segment.start,
                segment.flags,
                touched * page,
                exclusive * page
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribution_respects_ranges_prefixes_and_unknown_code() {
        let groups = ["vm".into(), "vm::call".into()];
        let listing = "1000 0010 T <vm::call::State>::read\n1010 t label\n1020 0008 D vm::data";
        let symbols = index(listing, &groups);
        let image = [Segment::parse("LOAD 0x0 0x1000 0x0 0x20 0x40 R E 0x1000", 4096).unwrap()];
        assert_eq!(owner(&symbols, &image, 0x100f), "vm::call");
        assert_eq!(owner(&symbols, &image, 0x1010), "@unresolved");
        assert_eq!(owner(&symbols, &image, 0x1020), "@unresolved");
        assert_eq!(owner(&symbols, &image, 0x1040), "@external");
    }

    #[test]
    fn aliases_cannot_give_one_group_other_groups_pages() {
        let groups = ["vm".into()];
        for listing in [
            "1000 0004 T vm::read\n1000 0004 W alias",
            "1000 0004 W alias\n1000 0004 T vm::read",
        ] {
            assert_eq!(owner(&index(listing, &groups), &[], 0x1003), "@alias");
        }
    }

    #[test]
    fn repeated_accesses_keep_exclusivity_until_a_second_group_touches_the_page() {
        let mut pages = Pages::default();
        pages.record(4095..4097, 4096, "a");
        pages.record(0..4096, 4096, "a");
        pages.record(7777..7778, 4096, "b");
        assert_eq!(
            pages.counts(),
            BTreeMap::from([("a", (2, 1)), ("b", (1, 0))])
        );
    }
}
