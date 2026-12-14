//! The forms the field sites project over (`quickening::quicken`): one table per family of field rows.

use super::super::quickening::{FieldSite, quicken_site};
use super::*;
use quench_rows::Dep;

/// The typed keyed read and write rows of each native kind (`element_typed_row`).
pub(super) const TYPED_FORMS: [LaneRow; 2 * quench_runtime::staged::typed_elements::NATIVE_KINDS] =
    typed_forms!(0 1 2 3 4 5 6 7 8);
macro_rules! typed_forms {
    ($($index:literal)*) => {
        [$(lane_row!(generated_row; ELEMENT_READ, ACC_NONE, TYPED_KIND_SITES[$index]),
        lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, TYPED_KIND_SITES[$index]),)*]
    };
}
use typed_forms;

/// Every other generated row the field-site pickers return, which `project_site` finds by its image:
/// each store opcode's plain row and one row per storage form, the
/// nested reads of each pair of hop classes and the general reads of `this` and of a register.
const FIELD_FORMS: &[LaneRow] = &[
    lane_row!(generated_row; FIELD_STORE, ACC_NONE, FLAG_UNREAD),
    lane_row!(generated_row; FIELD_STORE, ACC_NONE, own_site(this_store_op(FIELD_STORE), STORE_FLAT)),
    lane_row!(generated_row; FIELD_STORE, ACC_NONE, own_site(this_store_op(FIELD_STORE), STORE_INLINE)),
    lane_row!(generated_row; FIELD_STORE, ACC_NONE, own_site(this_store_op(FIELD_STORE), STORE_EXTRAS)),
    lane_row!(generated_row; FIELD_STORE, ACC_NONE, own_site(this_store_op(FIELD_STORE), STORE_EXTRAS_INLINE)),
    lane_row!(generated_row; FIELD_STORE_STRICT, ACC_NONE, FLAG_UNREAD),
    lane_row!(generated_row; FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(FIELD_STORE_STRICT), STORE_FLAT)),
    lane_row!(generated_row; FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(FIELD_STORE_STRICT), STORE_INLINE)),
    lane_row!(generated_row; FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(FIELD_STORE_STRICT), STORE_EXTRAS)),
    lane_row!(generated_row; FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(FIELD_STORE_STRICT), STORE_EXTRAS_INLINE)),
    lane_row!(generated_row; THIS_FIELD_STORE, ACC_NONE, FLAG_UNREAD),
    lane_row!(generated_row; THIS_FIELD_STORE, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE), STORE_FLAT)),
    lane_row!(generated_row; THIS_FIELD_STORE, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE), STORE_INLINE)),
    lane_row!(generated_row; THIS_FIELD_STORE, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE), STORE_EXTRAS)),
    lane_row!(generated_row; THIS_FIELD_STORE, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE), STORE_EXTRAS_INLINE)),
    lane_row!(generated_row; THIS_FIELD_STORE_STRICT, ACC_NONE, FLAG_UNREAD),
    lane_row!(generated_row; THIS_FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE_STRICT), STORE_FLAT)),
    lane_row!(generated_row; THIS_FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE_STRICT), STORE_INLINE)),
    lane_row!(generated_row; THIS_FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE_STRICT), STORE_EXTRAS)),
    lane_row!(generated_row; THIS_FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE_STRICT), STORE_EXTRAS_INLINE)),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_HOP_SITES[0][0]),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_HOP_SITES[0][1]),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_HOP_SITES[1][0]),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_HOP_SITES[1][1]),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GENERAL_THIS),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GENERAL_REGISTER),
];

/// The plain row of `op` (no site fact) of `FIELD_FORMS`: a store record's row before its site is read.
pub(super) const fn plain_field_row(op: u16) -> LaneRow {
    let mut k = 0;
    while k < FIELD_FORMS.len() {
        let row = FIELD_FORMS[k];
        if let Some(LeafRow::Generated {
            op: row_op,
            acc: ACC_NONE,
            flag: FLAG_UNREAD,
        }) = row.kind().leaf()
            && row_op == op
        {
            return row;
        }
        k += 1;
    }
    panic!("a plain field row of FIELD_FORMS")
}

/// The field form the storage form `site` of `op` quickens to where `at` saw it, resting on `dependency`
/// (`quicken_site`): `guard(site, leaf(op))`.
pub(super) fn project_site(
    at: FieldSite<'_>,
    op: u16,
    site: u8,
    dependency: Dep,
) -> Option<LaneRow> {
    quicken_site(at, FIELD_FORMS, op, site, dependency)
}

/// The field form of a site whose fact a picker proved listed (`project_site`).
pub(super) fn field_form(at: FieldSite<'_>, op: u16, site: u8, dependency: Dep) -> LaneRow {
    project_site(at, op, site, dependency).expect("a field form of FIELD_FORMS")
}
