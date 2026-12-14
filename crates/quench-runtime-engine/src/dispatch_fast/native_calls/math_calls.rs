//! dispatch_fast: the Math calls: their rows (`math_handler`, `math_native_miss`) and the field read
//! fused into the call (`install_math_field_call`, `math_row_resume`).
use super::*;

/// The records a one-argument Math call's callee field read sits before the call (`install_math_field_call`).
const ONE_ARG_FIELD_BACK: usize = 2;
/// The records a two-argument Math call's callee field read sits before the call (`install_math_field_call`).
const TWO_ARG_FIELD_BACK: usize = 3;
/// The records a two-argument Math call's first argument `Move` sits before the call (`install_math_field_call2`).
const TWO_ARG_FIRST_BACK: usize = 2;
/// The argument count of a two-argument Math call.
const TWO_ARGUMENTS: u16 = 2;
/// The handlers of one site come in pairs, `this` first, then a register's (`own_bound_handlers`).
const OWN_HANDLER_PAIR: usize = 2;

/// The Math functions whose call a site makes under its own handler, one instantiation of
/// `math_native_miss` per row: the native is a constant, so the site tests the callee's
/// identity and runs the native's staged row (`math_row_call`) with no dispatch on the native. Every other inline Math native keeps `call_math_miss`.
macro_rules! math_rows {
    ($($row:literal => $native:ident),* $(,)?) => {
        const fn math_row_native(row: u8) -> Native {
            match row { $($row => Native::$native,)* _ => unreachable!() }
        }
        pub(super) fn math_handler(native: Native) -> Option<LaneRow> {
            match native { $(Native::$native => Some(protocol_handler::<{ quench_runtime::staged::forms::PLAIN_CALL_ROW }, ACC_NONE, { protocol_family::LEAF_CALL | (MATH_KIND | $row) as u16 }>()),)* _ => None }
        }
        /// The miss body of Math row `row` (`leaf_call_miss_of`).
        pub(crate) const fn math_miss_of(row: u8) -> LaneRow {
            match row { $($row => lane_row!(math_native_miss::<$row>; $row),)* _ => lane_row!(call_math_miss) }
        }
        /// The Math rows, whose identity slots follow the builtin rows' (`NativeIdentities`).
        pub(super) const MATH_ROWS: usize = [$($row),*].len();
    };
}
math_rows!(
    0 => MathSqrt, 1 => MathAbs, 2 => MathFloor, 3 => MathCeil, 4 => MathRound, 5 => MathTrunc,
    6 => MathMin, 7 => MathMax, 8 => MathImul, 9 => MathFround, 10 => MathSign,
);

/// The staged row of Math row `row` (`number::math_call`), which every Math row has.
const fn math_row_call(row: u8) -> quench_runtime::staged::call_native::MathCall {
    match super::number::math_call(math_row_native(row)) {
        Some(call) => call,
        None => panic!("a Math row runs a staged row"),
    }
}

/// The handlers of a Math call's field read: `GetField` rows (`generated_row`) at the three Math call
/// sites (`MATH_CALL_SITE`, `MATH_CALL2_SITE`, `MATH_CALL2_CONST_SITE`). `FieldHit` reads a record
/// of these as an own-field read.
pub(crate) fn math_field_call_handlers() -> [LaneRow; 3] {
    [
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, MATH_CALL_SITE),
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, MATH_CALL2_SITE),
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, MATH_CALL2_CONST_SITE),
    ]
}

script_handler! {
    /// A `Call` site whose callee was the Math function of row `ROW` (`native_call_handler`): the shared
    /// in-place call (`in_place_call`) of its staged row of Number arguments (`staged::call_native::math_call`).
    /// Any other callee or argument takes `call_math_miss`.
    pub(crate) fn math_native_miss<ROW: u8>(cx, r, ip, i, view) {
        let mut body = MathLane { call: const { math_row_call(ROW) }, count: usize::from(ImmediateLayout::argument_count(i.imm())) };
        if in_place_call(cx, r, i, const { math_slot(ROW) }, const { math_row_native(ROW) }, &mut body).is_none() {
            sibling!(call_math_miss, r, ip, Carried::script_in(cx, view))
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

/// The rest of the Math call whose callee the field read `ip` (math site `SITE`) produced: the
/// argument copies and the call, as the records write them (the fused handler's three writes). The
/// callee's value is computed by the VM's Math function (`PropertyFrame::math_call`); a call the
/// frame does not compute continues at the record after the read, which makes the call as before.
/// Returns the record the row continues at.
#[inline(always)]
pub(crate) fn math_row_resume<
    F: quench_runtime::staged::PropertyFrame<quench_runtime::staged::Concrete>,
    const SITE: u8,
>(
    frame: &mut F,
    stage: &mut quench_runtime::staged::Concrete,
    r: Registers,
    ip: Ip,
    callee: u64,
) -> Ip {
    let first_ip = following(ip);
    if const { math_arity(SITE) == 1 } {
        one_argument_math_resume(frame, stage, r, first_ip, callee)
    } else {
        two_argument_math_resume::<F, SITE>(frame, stage, r, first_ip, callee)
    }
}

/// `math_row_resume` of a one-argument Math call: the `Move` of its argument at `first_ip`, then the call.
#[inline]
fn one_argument_math_resume<
    F: quench_runtime::staged::PropertyFrame<quench_runtime::staged::Concrete>,
>(
    frame: &mut F,
    stage: &mut quench_runtime::staged::Concrete,
    r: Registers,
    first_ip: Ip,
    callee: u64,
) -> Ip {
    // SAFETY: the installer matched the copies and the `Call` that follow in this view.
    unsafe {
        let (copy, call_ip) = (&*first_ip, following(first_ip));
        let call = &*call_ip;
        let argument = r.get(copy.b);
        let Some(value) = frame.math_call(stage, callee, [argument.to_bits(), 0], 1) else {
            return first_ip;
        };
        r.set(copy.a, argument);
        r.set(call.a, Value::from_bits(value));
        following(call_ip)
    }
}

/// `math_row_resume` of a two-argument Math call: the `Move`s of its arguments at `first_ip` and the
/// one after it (or the constant `SITE` names), then the call.
#[inline]
fn two_argument_math_resume<
    F: quench_runtime::staged::PropertyFrame<quench_runtime::staged::Concrete>,
    const SITE: u8,
>(
    frame: &mut F,
    stage: &mut quench_runtime::staged::Concrete,
    r: Registers,
    first_ip: Ip,
    callee: u64,
) -> Ip {
    // SAFETY: the installer matched the copies and the `Call` that follow in this view.
    unsafe {
        let (second_ip, call_ip) = (following(first_ip), following(following(first_ip)));
        let (first, second, call) = (&*first_ip, &*second_ip, &*call_ip);
        let second_value = if const { SITE == MATH_CALL2_CONST_SITE } {
            second.constant()
        } else {
            r.get(second.b)
        };
        let arguments = [r.get(first.b), second_value];
        let Some(value) = frame.math_call(
            stage,
            callee,
            [arguments[0].to_bits(), arguments[1].to_bits()],
            MATH_CALL2_ARITY,
        ) else {
            return first_ip;
        };
        r.set(first.a, arguments[0]);
        r.set(second.a, arguments[1]);
        r.set(call.a, Value::from_bits(value));
        following(call_ip)
    }
}

/// Fuses the call `call_ip`, which `native_call_handler` just gave Math row handler `handler`,
/// with the `GetField` of its callee and the `Move` of its one argument before it: the field
/// record's row (`MATH_CALL_SITE`) runs the read and the call (`math_row_resume`). The callee
/// register is the field's own read (`own_bound_handlers`), the copy a plain `Move` into the
/// call's one-value window.
pub(crate) fn install_math_field_call(cx: *mut LaneContext, call_ip: Ip, native: Native) {
    if math_handler(native).is_none() {
        return;
    }
    // SAFETY: `call_ip` is a record of the running view, which starts at the context's base.
    let base = unsafe { (*cx).base };
    let pc = unsafe { record_pc(cx, call_ip) } as isize;
    if pc < ONE_ARG_FIELD_BACK as isize {
        return;
    }
    // SAFETY: as below; a two-argument call has its field record three before it.
    let call = unsafe { &*call_ip };
    if ImmediateLayout::argument_count(call.imm()) == TWO_ARGUMENTS {
        if pc >= TWO_ARG_FIELD_BACK as isize {
            install_math_field_call2(cx, call_ip);
        }
        return;
    }
    // SAFETY: both records precede the call in the same view.
    let (copy_ip, field_ip) = unsafe { (call_ip.sub(1), call_ip.sub(ONE_ARG_FIELD_BACK)) };
    if one_argument_field_shape(base, call, copy_ip, field_ip) {
        requicken(
            cx,
            field_ip,
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, MATH_CALL_SITE), rewrite::Rule::Quicken,
        );
    }
}

/// The kind of the record at `ip` of the view whose first record is `base`.
fn kind_in(base: Ip, ip: Ip) -> RowKind {
    // SAFETY: `ip` is a record of the view at `base`, as every caller here holds.
    unsafe { record_kind(base, ip) }
}

/// Whether the record at `ip` runs a callee field read of `own_bound_handlers`' register slots.
fn runs_callee_read(base: Ip, ip: Ip) -> bool {
    let kind = kind_in(base, ip);
    own_bound_handlers()[1..]
        .iter()
        .step_by(OWN_HANDLER_PAIR)
        .any(|row| row.kind() == kind)
}

/// Whether the one-argument call `call` takes its one argument by the `Move` at `copy_ip` into its window,
/// and its callee by the field read at `field_ip`, the callee register's own read (`install_math_field_call`).
fn one_argument_field_shape(base: Ip, call: &LaneInstruction, copy_ip: Ip, field_ip: Ip) -> bool {
    // SAFETY: both records are of the view at `base`, as the caller checked.
    let (copy, field) = unsafe { (&*copy_ip, &*field_ip) };
    let one_argument = ImmediateLayout::argument_count(call.imm()) == 1
        && ImmediateLayout::call_window_base(call.imm()) == copy.a;
    let move_kind = lane_row!(generated_row; quench_runtime::staged::MOVE_ROW, ACC_NONE, FLAG_UNREAD)
        .kind();
    let copies = kind_in(base, copy_ip) == move_kind;
    let reads_callee = field.a == call.b && runs_callee_read(base, field_ip);
    one_argument && copies && reads_callee && copy.a != field.a
}

/// Whether the field read at `field_ip` is the two-argument call `call`'s callee, its register outside the call's
/// two-value window at `window` (`install_math_field_call2`).
fn reads_callee_field(base: Ip, call: &LaneInstruction, field_ip: Ip, window: u16) -> bool {
    // SAFETY: the field record is of the view at `base`, as the caller checked.
    let field = unsafe { &*field_ip };
    field.a == call.b
        && field.a != window
        && field.a != window + 1
        && runs_callee_read(base, field_ip)
}

/// `install_math_field_call` of a two-argument call: a field record, a `Move` of the first
/// argument and a `Move` or `LoadConst` of the second into the call's two-value window.
fn install_math_field_call2(cx: *mut LaneContext, call_ip: Ip) {
    // SAFETY: `call_ip` is a record of the running view, which starts at the context's base.
    let base = unsafe { (*cx).base };
    // SAFETY: the three records precede the call in the same view (the caller checked).
    let (second_ip, first_ip, field_ip) = unsafe {
        (
            call_ip.sub(1),
            call_ip.sub(TWO_ARG_FIRST_BACK),
            call_ip.sub(TWO_ARG_FIELD_BACK),
        )
    };
    let (call, second, first) = unsafe { (&*call_ip, &*second_ip, &*first_ip) };
    let window = ImmediateLayout::call_window_base(call.imm());
    let copy_kind = lane_row!(generated_row; quench_runtime::staged::MOVE_ROW, ACC_NONE, FLAG_UNREAD)
        .kind();
    let load_kind =
        lane_row!(generated_row; quench_runtime::staged::LOAD_CONST_ROW, ACC_NONE, FLAG_UNREAD)
            .kind();
    let (first_kind, second_kind) = (kind_in(base, first_ip), kind_in(base, second_ip));
    let constant_second = second_kind == load_kind;
    let shaped = first_kind == copy_kind
        && (second_kind == copy_kind || constant_second)
        && first.a == window
        && second.a == window + 1;
    if shaped && reads_callee_field(base, call, field_ip, window) {
        let row = if constant_second {
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, MATH_CALL2_CONST_SITE)
        } else {
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, MATH_CALL2_SITE)
        };
        requicken(cx, field_ip, row, rewrite::Rule::Quicken);
    }
}
