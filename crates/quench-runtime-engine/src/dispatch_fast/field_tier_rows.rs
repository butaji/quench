//! The rows of the single-read `GetField` cache tiers. One table holds every tier's rows, indexed
//! by the tier's discriminant (`FieldSiteTier`); the plain read, the returning read and the local
//! field miss look their rows up here rather than matching the tier again.

use super::*;

/// The rows one cache tier's records take.
#[derive(Clone, Copy)]
pub(super) struct TierRows {
    /// The `this` and register rows of a single-base read (`single_base_handler`), for a tier that
    /// has them.
    pub(super) single: Option<(LaneRow, LaneRow)>,
    /// Whether a receiver outside the object records keeps the returning read general
    /// (`returning_kind`).
    pub(super) cell_general: bool,
    /// The kind of the tier's returning record (`field_return_row`); `None` for the own read.
    pub(super) returning: Option<u8>,
}

const TIER_ROWS: [TierRows; 7] = [
    // Nested: its steps' rows are chosen by the read, which names no single base.
    TierRows { single: None, cell_general: false, returning: Some(RETURNING_FIELD_NESTED) },
    // General
    TierRows { single: None, cell_general: false, returning: Some(RETURNING_FIELD) },
    // Getter
    TierRows {
        single: Some((
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GETTER_THIS, false),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GETTER_REGISTER, false),
        )),
        cell_general: false,
        returning: Some(RETURNING_FIELD_GETTER),
    },
    // Polymorphic
    TierRows {
        single: Some((
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, POLYMORPHIC_SITE, false),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, POLYMORPHIC_SITE, false),
        )),
        cell_general: false,
        returning: Some(RETURNING_FIELD_POLYMORPHIC),
    },
    // Holder
    TierRows {
        single: Some((
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HELD_SITE_THIS, false),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HELD_SITE_REGISTER, false),
        )),
        cell_general: true,
        returning: Some(RETURNING_FIELD_HOLDER),
    },
    // Inherited
    TierRows {
        single: Some((
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, INHERITED_THIS, false),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, INHERITED_REGISTER, false),
        )),
        cell_general: true,
        returning: Some(RETURNING_FIELD_INHERITED),
    },
    // Own: its records' rows depend on the receiver's layout, so the read decides them.
    TierRows { single: None, cell_general: true, returning: None },
];

/// The single-base row of `tier` for a record of base `base`: its `this` or register row, else
/// `nested`, the row of a base that names no single register (`single_base_handler`).
pub(super) fn single_tier_row(tier: FieldSiteTier, base: FieldBase, nested: LaneRow) -> LaneRow {
    match TIER_ROWS[tier as usize].single {
        Some((this, register)) => single_base_handler(base, this, register, nested),
        None => nested,
    }
}

/// The `RETURNING_FIELD*` kind a returning single-read record takes at a site of `tier`: the
/// tier's own kind, or the general `RETURNING_FIELD` where the base is not a single one, or a
/// receiver outside the object records meets a tier that reads only object records.
pub(super) fn returning_kind(tier: FieldSiteTier, single_base: bool, cell_receiver: bool) -> Option<u8> {
    let rows = TIER_ROWS[tier as usize];
    if (tier != FieldSiteTier::Nested && !single_base) || (cell_receiver && rows.cell_general) {
        Some(RETURNING_FIELD)
    } else {
        rows.returning
    }
}
