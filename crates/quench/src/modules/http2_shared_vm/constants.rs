//! `http2.constants` (internalBinding('http2').constants), in Node's order: protocol
//! values read from the framing and connection layers that own them, the rest as data.
//! The table is the concatenation of its segments, in that order.

#[derive(Clone, Copy)]
pub(super) enum Constant {
    Number(f64),
    Text(&'static str),
}

#[path = "constants/header_names.rs"]
mod header_names;
#[path = "constants/methods.rs"]
mod methods;
#[path = "constants/protocol.rs"]
mod protocol;
#[path = "constants/status_codes.rs"]
mod status_codes;

const SEGMENTS: [&[(&str, Constant)]; 4] = [
    protocol::TABLE,
    header_names::TABLE,
    methods::TABLE,
    status_codes::TABLE,
];

const ENTRIES: usize = protocol::TABLE.len()
    + header_names::TABLE.len()
    + methods::TABLE.len()
    + status_codes::TABLE.len();

pub(super) const CONSTANTS: [(&str, Constant); ENTRIES] = concat(&SEGMENTS);

/// The segments' entries, one after another, in a single array.
const fn concat<const N: usize>(
    segments: &[&[(&'static str, Constant)]],
) -> [(&'static str, Constant); N] {
    let mut out = [("", Constant::Number(0.0)); N];
    let mut next = 0;
    let mut segment = 0;
    while segment < segments.len() {
        let mut index = 0;
        while index < segments[segment].len() {
            out[next] = segments[segment][index];
            next += 1;
            index += 1;
        }
        segment += 1;
    }
    assert!(next == N);
    out
}
