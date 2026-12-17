//! Intersection of executed addresses. Sharing a page need not mean
//! sharing a single instruction, so group the bytes before the pages.
use super::{BTreeMap, Bytes, Integrity, Segment};
use std::io::BufReader;

fn instructions(path: &str, main: usize, text: &Segment) -> Bytes {
    let mut input = BufReader::new(std::fs::File::open(path).expect("open trace"));
    let mut check = Integrity::default();
    let mut line = String::new();
    let mut entered = false;
    let mut bytes = Bytes::new(text.end - text.start);
    while let Some((instruction, address, size)) = check.next_reference(&mut input, &mut line) {
        if instruction && (text.start..text.end).contains(&address) {
            entered |= address == main;
            assert!(size <= text.end - address);
            bytes.mark(address - text.start, size);
        }
    }
    assert!(
        check.complete() && entered,
        "incomplete trace or missing main in {path}"
    );
    bytes
}

/// Index bits 0, 1 and 2 denote Lua, JS and Wasm respectively.
fn partition(guests: [&[u64]; 3]) -> [usize; 8] {
    let mut counts = [0; 8];
    for word in 0..guests[0].len() {
        let words = guests.map(|guest| guest[word]);
        let mut used = words[0] | words[1] | words[2];
        while used != 0 {
            let bit = used.trailing_zeros();
            let [lua, js, wasm] = words.map(|w| ((w >> bit) & 1) as usize);
            counts[lua | (js << 1) | (wasm << 2)] += 1;
            used &= used - 1;
        }
    }
    counts
}

pub(super) fn report(
    segments: &[Segment],
    markers: &BTreeMap<usize, &str>,
    page: usize,
    paths: &[String; 3],
) {
    let main = *markers.iter().find(|(_, name)| **name == "cli").unwrap().0;
    let mut executable = segments.iter().filter(|s| s.flags.contains('E'));
    let text = executable.next().expect("missing executable segment");
    assert!(
        executable.next().is_none(),
        "expected one executable segment"
    );
    let traces = paths.each_ref().map(|path| instructions(path, main, text));
    let width = page / Bytes::BITS;
    println!("page_start,page_bytes,lua,js,lua_js,wasm,lua_wasm,js_wasm,lua_js_wasm");
    for start in (0..traces[0].0.len()).step_by(width) {
        let slices = traces
            .each_ref()
            .map(|trace| &trace.0[start..(start + width).min(trace.0.len())]);
        let counts = partition(slices);
        if counts != [0; 8] {
            let address = text.start + start * Bytes::BITS;
            let [_, a, b, c, d, e, f, g] = counts;
            println!("{address:#x},{page},{a},{b},{c},{d},{e},{f},{g}");
        }
    }
}

#[test]
fn sharing_a_page_does_not_imply_sharing_code() {
    assert_eq!(partition([&[1], &[2], &[4]]), [0, 1, 1, 0, 1, 0, 0, 0]);
}

#[test]
fn exact_membership_partitions_the_union_across_words() {
    let sets = partition([&[0b1010101, 1], &[0b1100110, 1], &[0b1111000, 1]]);
    assert_eq!(sets, [0, 1, 1, 1, 1, 1, 1, 2]);
}
