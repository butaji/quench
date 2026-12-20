//! Unicode 17.0.0 property range tables and Emoji properties of strings (zero-dep, packed `re_props.bin`).
//! Source: Test262 `built-ins/RegExp/property-escapes/generated/*.js`.

use std::collections::HashSet;
use std::sync::OnceLock;

const DATA: &[u8] = include_bytes!("re_props.bin");

pub(super) struct EmojiSet {
    seqs: HashSet<&'static [u8]>,
    max_len: usize,
}

struct Table {
    props: Vec<(&'static str, u32, u32)>,
    ranges: Vec<(u32, u32)>,
    emoji: Vec<(&'static str, EmojiSet)>,
    rgi_emoji: EmojiSet,
}

fn read_u16(at: &mut usize) -> u16 {
    let v = u16::from_le_bytes([DATA[*at], DATA[*at + 1]]);
    *at += 2;
    v
}

fn read_u32(at: &mut usize) -> u32 {
    let v = u32::from_le_bytes([DATA[*at], DATA[*at + 1], DATA[*at + 2], DATA[*at + 3]]);
    *at += 4;
    v
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut at = 0;
        let n_props = read_u32(&mut at) as usize;
        let n_ranges = read_u32(&mut at) as usize;
        let mut props = Vec::with_capacity(n_props);
        for _ in 0..n_props {
            let name_len = read_u16(&mut at) as usize;
            let start = read_u32(&mut at);
            let end = read_u32(&mut at);
            let name = std::str::from_utf8(&DATA[at..at + name_len]).expect("UTF-8 property name");
            at += name_len;
            props.push((name, start, end));
        }
        let mut ranges = Vec::with_capacity(n_ranges);
        for _ in 0..n_ranges {
            ranges.push((read_u32(&mut at), read_u32(&mut at)));
        }
        let mut emoji = Vec::new();
        let mut rgi_seqs = HashSet::new();
        let mut rgi_max = 0usize;
        if at < DATA.len() {
            let n_sets = read_u32(&mut at) as usize;
            emoji.reserve(n_sets);
            for _ in 0..n_sets {
                let name_len = read_u16(&mut at) as usize;
                let count = read_u32(&mut at) as usize;
                let name = std::str::from_utf8(&DATA[at..at + name_len]).expect("UTF-8 emoji set name");
                at += name_len;
                let mut seqs = HashSet::with_capacity(count);
                let mut max_len = 0usize;
                for _ in 0..count {
                    let slen = DATA[at] as usize;
                    at += 1;
                    let s = &DATA[at..at + slen];
                    at += slen;
                    max_len = max_len.max(slen);
                    rgi_max = rgi_max.max(slen);
                    seqs.insert(s);
                    rgi_seqs.insert(s);
                }
                emoji.push((name, EmojiSet { seqs, max_len }));
            }
        }
        debug_assert_eq!(at, DATA.len());
        Table { props, ranges, emoji, rgi_emoji: EmojiSet { seqs: rgi_seqs, max_len: rgi_max } }
    })
}

#[inline]
pub(super) fn lookup(key: &str) -> Option<&'static [(u32, u32)]> {
    let t = table();
    let idx = t.props.binary_search_by_key(&key, |&(k, _, _)| k).ok()?;
    let (_, start, end) = t.props[idx];
    Some(&t.ranges[start as usize..end as usize])
}

#[inline]
pub(super) fn match_emoji_all(name: &str, bytes: &[u8]) -> Option<bool> {
    let t = table();
    let set = if name == "RGI_Emoji" {
        &t.rgi_emoji
    } else {
        &t.emoji.iter().find(|&&(k, _)| k == name)?.1
    };
    if bytes.is_empty() { return Some(false); }
    let mut pos = 0usize;
    while pos < bytes.len() {
        let hi = set.max_len.min(bytes.len() - pos);
        let mut step = 0usize;
        for len in (1..=hi).rev() {
            if set.seqs.contains(&bytes[pos..pos + len]) {
                step = len;
                break;
            }
        }
        if step == 0 { return Some(false); }
        pos += step;
    }
    Some(true)
}
