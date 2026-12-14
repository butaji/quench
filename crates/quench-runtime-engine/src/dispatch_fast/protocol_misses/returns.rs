//! Protocol misses of returns and returning records (`protocol_family::RETURN`).

use super::super::*;

/// Kinds of the RETURN family's parameter codes: a returning record's kind (`RETURNING_*`, 0..=12),
/// then a `Return` (`RETURN_KIND`) and a `LoadConst` fused into its `Return` (`CONSTANT_KIND`).
pub(crate) const RETURN_KIND: u8 = 13;
pub(crate) const CONSTANT_KIND: u8 = 14;
/// Leaf forms a return record takes (`LeafForm`, 0..=4).
pub(crate) const LEAF_FORMS: u8 = 5;
/// Kinds of a returning constant-right `Binary` (`returning_operator_row`): `OPERATOR_KIND` plus the
/// operator's `BinaryOperator` value, so each operator is its own kind (values up to 21 fit the byte).
pub(crate) const OPERATOR_KIND: u8 = 15;

/// The RETURN family's parameter code of a record of `kind` at leaf form `leaf`:
/// `kind * LEAF_FORMS + leaf`, which fits the byte for every kind above.
pub(crate) const fn returning_code(kind: u8, leaf: u8) -> u8 {
    kind * LEAF_FORMS + leaf
}

/// The RETURN family's parameter of a returning constant-right `Binary` of operator `operator` at leaf
/// form `leaf` (`returning_operator_row`'s MISS).
pub(crate) const fn operator_return_code(operator: u8, leaf: u8) -> u16 {
    protocol_family::RETURN | (returning_code(OPERATOR_KIND + operator, leaf) as u16)
}

/// The leaf form a returning constant-right `Binary` keys its instances by (`returning_operator_row`'s and
/// `returning_operator_miss`'s LEAF), so the leaves that compile alike share one instance. Release code reads
/// the leaf only as whether a leaf runs (`LaneScriptReturn::leaf`); its exact form reaches the code only in
/// `lane_return_leaf`'s debug check, so a debug build keeps every form.
pub(crate) const fn operator_leaf_key(leaf: u8) -> u8 {
    if cfg!(debug_assertions) || leaf == quench_runtime::staged::call_leaf::NOT_LEAF {
        leaf
    } else {
        quench_runtime::staged::call_leaf::PLAIN_LEAF
    }
}

/// A `match` on `$leaf` (0..=4) that binds `$l` to the const leaf form, as `by_leaf!` does for a
/// const generic: here for a runtime parameter, so each arm is its own instantiation.
macro_rules! leaf_arms {
    ($leaf:expr, |$l:ident| $body:expr) => {
        match $leaf {
            0 => {
                const $l: u8 = 0;
                $body
            }
            1 => {
                const $l: u8 = 1;
                $body
            }
            2 => {
                const $l: u8 = 2;
                $body
            }
            3 => {
                const $l: u8 = 3;
                $body
            }
            _ => {
                const $l: u8 = 4;
                $body
            }
        }
    };
}

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::RETURN | parameters })`), where `parameters` is
/// `returning_code(kind, leaf)`.
pub(crate) const fn return_miss_of(parameters: u8) -> LaneRow {
    let kind = parameters / LEAF_FORMS;
    let leaf = parameters % LEAF_FORMS;
    match kind {
        RETURN_KIND => leaf_arms!(leaf, |L| lane_row!(return_miss::<L>; L)),
        CONSTANT_KIND => leaf_arms!(leaf, |L| lane_row!(return_constant_miss::<L>; L)),
        kind if kind >= OPERATOR_KIND => leaf_arms!(
            leaf,
            |L| match returning_operator_miss_of::<L>(kind - OPERATOR_KIND) {
                Some(handler) => handler,
                None => lane_row!(general_step_in_lane),
            }
        ),
        _ => match returning_field_miss_of(kind, leaf) {
            Some(handler) => handler,
            None => match returning_value_miss_of(kind, leaf) {
                Some(handler) => handler,
                None => lane_row!(general_step_in_lane),
            },
        },
    }
}

/// The miss of a returning field record (`RETURNING_FIELD*`) of `kind` at leaf form `leaf`, or `None`
/// for another kind.
const fn returning_field_miss_of(kind: u8, leaf: u8) -> Option<LaneRow> {
    Some(match kind {
        RETURNING_FIELD => leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_FIELD, L>; RETURNING_FIELD, L)),
        RETURNING_FIELD_OWN => leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_FIELD_OWN, L>; RETURNING_FIELD_OWN, L)),
        RETURNING_FIELD_POLYMORPHIC => {
            leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_FIELD_POLYMORPHIC, L>; RETURNING_FIELD_POLYMORPHIC, L))
        }
        RETURNING_FIELD_HOLDER => {
            leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_FIELD_HOLDER, L>; RETURNING_FIELD_HOLDER, L))
        }
        RETURNING_FIELD_INHERITED => {
            leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_FIELD_INHERITED, L>; RETURNING_FIELD_INHERITED, L))
        }
        _ => return returning_access_miss_of(kind, leaf),
    })
}

/// The miss of a returning field record of a nested, private or getter read (`RETURNING_FIELD_*`)
/// of `kind` at leaf form `leaf`, or `None` for another kind.
const fn returning_access_miss_of(kind: u8, leaf: u8) -> Option<LaneRow> {
    Some(match kind {
        RETURNING_FIELD_NESTED => {
            leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_FIELD_NESTED, L>; RETURNING_FIELD_NESTED, L))
        }
        RETURNING_FIELD_PRIVATE => {
            leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_FIELD_PRIVATE, L>; RETURNING_FIELD_PRIVATE, L))
        }
        RETURNING_FIELD_GETTER => {
            leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_FIELD_GETTER, L>; RETURNING_FIELD_GETTER, L))
        }
        _ => return None,
    })
}

/// The miss of a returning value record (`RETURNING_UNARY`..`RETURNING_LITERAL`) of `kind` at leaf form
/// `leaf`, or `None` for another kind.
const fn returning_value_miss_of(kind: u8, leaf: u8) -> Option<LaneRow> {
    Some(match kind {
        RETURNING_UNARY => leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_UNARY, L>; RETURNING_UNARY, L)),
        RETURNING_BINARY => leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_BINARY, L>; RETURNING_BINARY, L)),
        RETURNING_OBJECT => leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_OBJECT, L>; RETURNING_OBJECT, L)),
        RETURNING_OBJECT_LITERAL => {
            leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_OBJECT_LITERAL, L>; RETURNING_OBJECT_LITERAL, L))
        }
        RETURNING_LITERAL => {
            leaf_arms!(leaf, |L| lane_row!(returning_miss::<RETURNING_LITERAL, L>; RETURNING_LITERAL, L))
        }
        _ => return None,
    })
}
