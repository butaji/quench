//! Only native rows admitted by the catalog need a concrete handler.
use super::*;

/// Keep the handler and its image on the same const parameter.
const fn handler<const ROW: u8>() -> LaneRow {
    lane_row!(lane_call_in_place::<ROW>; ROW)
}

// Enumerate the two nibbles of a row index once at compile time. Only the
// populated prefix escapes const evaluation into rustc's codegen graph.
macro_rules! handlers {
    (low $hi:literal, ($($lo:literal),*)) => {
        [$(handler::<{ ($hi << 4) | $lo }>()),*]
    };
    (high ($($hi:literal),*), $digits:tt) => {
        [$(handlers!(low $hi, $digits)),*]
    };
    ($digits:tt) => { handlers!(high $digits, $digits) };
}

pub(super) const IN_PLACE_HANDLERS: [LaneRow; IN_PLACE_ROWS] = {
    let handlers = handlers!((0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15));
    *handlers.as_flattened().first_chunk().unwrap()
};

#[test]
fn native_catalog_round_trips_through_handler_images() {
    use quench_runtime::vm::engine_types::RowKind;

    let mut row = 0;
    for index in 0..Native::COUNT {
        let native = Native::from_discriminant(index).unwrap();
        let selected = in_place_handler(native);
        if !super::super::in_place_natives::runs_no_guest_code(native) {
            assert!(selected.is_none());
            continue;
        }
        let kind = RowKind::of("lane_call_in_place", &[row as u64]);
        assert_eq!(selected.unwrap().kind(), kind);
        assert_eq!(in_place_row_native(row as u8), native);
        row += 1;
    }
    assert_eq!(row, IN_PLACE_HANDLERS.len());
}
