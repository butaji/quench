use super::*;

/// The holes of a `heap` row no table names: its operand holes laid out by the heap's shape.
pub(super) fn fallback_holes(
    decoded: &Decoded,
    heap: Heap,
    base: u64,
    entry: bool,
    dst_hole: u64,
    a_hole: u64,
    b_hole: u64,
) -> [u64; HOLES] {
    padded_holes(match heap {
        Heap::Store | Heap::TypedStore(_) => [base, a_hole, b_hole],
        Heap::This => [dst_hole, 0, 0],
        Heap::Index | Heap::TypedIndex(_) if entry => [dst_hole, decoded.hole, b_hole],
        // A narrow element decodes through the upper-word table (`elements::record_element`).
        Heap::Index => {
            return padded_holes([
                dst_hole,
                a_hole,
                b_hole,
                0,
                quench_runtime::value::NarrowLayout::upper_words() as u64,
            ]);
        }
        Heap::Field | Heap::TypedLength => [dst_hole, decoded.hole, 0],
        Heap::Instanceof => {
            let link = decoded
                .instanceof
                .map_or(0, |(_, fact)| u64::from(fact.link));
            [
                dst_hole | a_hole << numeric::site_bits::SITE_OBJECT_AT,
                b_hole | link << numeric::site_bits::HELD_LINK_AT,
                decoded.hole,
            ]
        }
        _ => [dst_hole, a_hole, b_hole],
    })
}
