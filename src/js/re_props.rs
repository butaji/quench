//! Unicode 17.0.0 property range tables (zero-dep, O(log N) lookup from packed `re_props.bin`).
//! Source: Test262 `built-ins/RegExp/property-escapes/generated/*.js`.

use std::sync::OnceLock;

const DATA: &[u8] = include_bytes!("re_props.bin");

struct Table {
    props: Vec<(&'static str, u32, u32)>,
    ranges: Vec<(u32, u32)>,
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
        debug_assert_eq!(at, DATA.len());
        Table { props, ranges }
    })
}

#[inline]
pub(super) fn lookup(key: &str) -> Option<&'static [(u32, u32)]> {
    let t = table();
    let idx = t.props.binary_search_by_key(&key, |&(k, _, _)| k).ok()?;
    let (_, start, end) = t.props[idx];
    Some(&t.ranges[start as usize..end as usize])
}
