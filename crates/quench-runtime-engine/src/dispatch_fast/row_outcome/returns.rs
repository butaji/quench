//! The resolution of `returning_miss`: the value a returning value record computes, or the transfer
//! its miss makes. The handler is one `finish_row!` over it (`read_memo_rows.rs`), and a `Next`
//! completes the record's activation as its leaf form says (`lane_return_value!`).

use super::*;

/// `returning_miss<KIND, LEAF>`: the decision of a value record that returns its result from the
/// frame. The value its kind computes completes the activation (`Next`); a value the kind does not
/// compute takes the record's general step, which completes the activation with it as well.
pub(crate) fn resolve_returning_miss<const KIND: u8, const LEAF: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> RowOutcome {
    match kind_value::<KIND, LEAF>(cx, r, ip, i, view) {
        Ok(Some(value)) => RowOutcome::Next(value),
        Ok(None) => RowOutcome::Resume(general_step(cx, r, ip, Carried::script_in(cx, view))),
        Err(outcome) => outcome,
    }
}

/// The value a returning record of `KIND` computes: `Some` where its kind computes one, `None` where
/// its general step takes the record, or `Err` the transfer its miss makes.
fn kind_value<const KIND: u8, const LEAF: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Result<Option<Value>, RowOutcome> {
    match KIND {
        RETURNING_FIELD_OWN
        | RETURNING_FIELD_POLYMORPHIC
        | RETURNING_FIELD_HOLDER
        | RETURNING_FIELD_INHERITED => single_entry_field::<KIND, LEAF>(cx, r, ip, i).map(Some),
        RETURNING_FIELD_PRIVATE => private_field::<LEAF>(cx, r, ip, i).map(Some),
        RETURNING_FIELD_NESTED => nested_field::<LEAF>(cx, r, ip, i).map(Some),
        RETURNING_FIELD_GETTER => Err(getter_field::<LEAF>(cx, r, ip, i)),
        RETURNING_FIELD => plain_field(cx, r, ip, i, view),
        _ => computed_value::<KIND>(cx, r, ip, i),
    }
}

/// The record's miss as a plain returning field read: the row `returning_miss` of `RETURNING_FIELD`.
fn plain_field_miss<const LEAF: u8>() -> RowOutcome {
    RowOutcome::Sibling(lane_row!(returning_miss::<RETURNING_FIELD, LEAF>; RETURNING_FIELD, LEAF))
}

/// A single-entry field read (`_OWN`, `_HOLDER`, `_INHERITED`, `_POLYMORPHIC`): its hit answers the record.
/// A polymorphic miss takes the plain field row; the others take the row that moves the record
/// (`row_returning_field_miss`).
fn single_entry_field<const KIND: u8, const LEAF: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Result<Value, RowOutcome> {
    let vm = unsafe { vm(cx) };
    let code = unsafe { &*(*cx).code };
    let value = unsafe { single_field_base_in_lane(cx, r, FieldBase(i.b)) }.and_then(|object| {
        if KIND == RETURNING_FIELD_POLYMORPHIC {
            polymorphic_read(cx, vm, code, ip, object).map(|(value, _)| value)
        } else {
            returning_field_hit::<KIND>(vm, code, object, i.c)
        }
    });
    match value {
        Some(value) => Ok(value),
        None if KIND == RETURNING_FIELD_POLYMORPHIC => Err(plain_field_miss::<LEAF>()),
        None => Err(RowOutcome::Sibling(
            lane_row!(row_returning_field_miss::<LEAF>; LEAF),
        )),
    }
}

/// A private field read: the value it reads answers the record, a miss takes the plain field row.
fn private_field<const LEAF: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Result<Value, RowOutcome> {
    let code = unsafe { &*(*cx).code };
    let value = unsafe { field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) }
        .and_then(|object| {
            lane_frame::LaneFrame::<ACC_NONE>::private_value(cx, ip.addr(), code, object, Atom::from_raw(i.imm()))
        });
    value.ok_or_else(plain_field_miss::<LEAF>)
}

/// A nested field read: the value it reads answers the record, a miss takes the plain field row.
fn nested_field<const LEAF: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Result<Value, RowOutcome> {
    unsafe { nested_hit_in_lane(cx, r, ip, i) }.ok_or_else(plain_field_miss::<LEAF>)
}

/// A read that meets its site's getter activates it, as `lane_get_field` does: the record returns from
/// the frame, so the getter's completion completes this activation too (`complete_activation_in_lane`).
fn getter_field<const LEAF: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> RowOutcome {
    match getter_activation_in_lane(cx, r, ip, i) {
        Ok((registers, base)) => RowOutcome::Continue(registers, base, Carried::script(cx)),
        // A native getter that raised is not called again: the general path raises it.
        Err(next) if unsafe { vm(cx) }.lane.completion.is_raised() => RowOutcome::Frame(next),
        Err(_) => plain_field_miss::<LEAF>(),
    }
}

/// A plain field read: its value answers the record, else the record's getter activates as the read does.
fn plain_field(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Result<Option<Value>, RowOutcome> {
    match unsafe { field_value_in_lane(cx, r, i) } {
        Some(value) => Ok(Some(value)),
        None => Err(match getter_activation_in_lane(cx, r, ip, i) {
            Ok((registers, base)) => {
                RowOutcome::Continue(registers, base, Carried::script_in(cx, view))
            }
            Err(next) => RowOutcome::Frame(next),
        }),
    }
}

/// The value of a record whose kind computes it: an operation, an object, or a literal.
fn computed_value<const KIND: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Result<Option<Value>, RowOutcome> {
    match KIND {
        RETURNING_UNARY | RETURNING_BINARY => operation_value::<KIND>(cx, r, ip, i),
        RETURNING_OBJECT => Ok(Some(object_pair_in_lane(cx, r, i.imm(), [i.b, i.c]))),
        RETURNING_OBJECT_LITERAL => Ok(Some(object_literal_value_in_lane(
            cx,
            r,
            i.imm(),
            literal_window_in_lane(i),
        ))),
        _ => Ok(unsafe { literal_value_in_lane(cx, r, i) }),
    }
}

/// A unary or binary operation: the lane's own value where it has one, else the general operation in
/// place, whose raise goes on where `operation_in_place` unwound it.
fn operation_value<const KIND: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Result<Option<Value>, RowOutcome> {
    let unary = KIND == RETURNING_UNARY;
    let own = unsafe {
        if unary {
            unary_value(cx, r, i)
        } else {
            returning_binary_value_in_lane(cx, r, i)
        }
    };
    match own {
        Some(value) => Ok(Some(value)),
        None => operation_in_place(cx, ip, r, i, unary)
            .map(Some)
            .map_err(RowOutcome::Frame),
    }
}
