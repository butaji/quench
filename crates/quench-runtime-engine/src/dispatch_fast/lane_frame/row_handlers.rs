//! The row handlers of each by-name, scoped, closure and register form, and the row tests over them.

use super::*;

/// The hand handler of checked local access `op`, which the lane takes for a record whose slot its
/// frame's locals do not hold (an environment's, a mapped `arguments`' or a self binding's): the
/// opening of an environment slot's dead zone in place, else `row_miss`, as the row would only leave
/// there.
pub(crate) fn checked_local_hand(op: Op) -> LaneRow {
    // An environment slot's dead zone opens in place (`open_environment_slot_in_lane`).
    match quench_runtime::staged::local_access_row(op) {
        Some(quench_runtime::bytecode::index::INITIALIZE_TDZ) => {
            lane_row!(super::super::environment_steps::open_environment_slot_in_lane)
        }
        _ => row_miss::<FLAG_UNREAD>(op),
    }
}

/// Where opcode `op`'s row leaves when its words do not decide it: the VM's general step, or for
/// a capture read the lane's walk, which requickens the record to the root binding it finds
/// (`load_capture_walk_miss`), for a store the first-run resolution of a global name
/// (`store_name_first_miss`).
pub(crate) const fn row_miss<const FLAG: u8>(op: Op) -> LaneRow {
    // A numeric local target's result is the general step's to complete (`Vm::run_row_completed`).
    if local_result_site(op as u16, FLAG) {
        return lane_row!(general_step_in_lane);
    }
    // A `Binary` the row leaves tries the lane's pure operation before the general step.
    if quench_runtime::staged::computes_binary(op)
        && matches!(
            quench_runtime::staged::miss(op),
            quench_runtime::staged::Miss::General
        )
    {
        return lane_row!(super::super::binary_miss_in_lane);
    }
    match quench_runtime::staged::miss(op) {
        quench_runtime::staged::Miss::WalkScopes => lane_row!(super::super::load_capture_walk_miss),
        quench_runtime::staged::Miss::StoreNameFirst => match FLAG {
            // A window's store the scope does not take leaves to the general step.
            FLAG_SCOPE => lane_row!(super::super::exit_lane),
            _ => lane_row!(super::super::store_name_first_miss),
        },
        quench_runtime::staged::Miss::NameLoad(load) => name_load_miss::<FLAG>(load),
        quench_runtime::staged::Miss::General | quench_runtime::staged::Miss::CompareChain => {
            lane_row!(general_step_in_lane)
        }
    }
}

/// The row handler of by-name load `load` for a record in binding state `FLAG` (`generated_row`'s
/// instantiation over the load's opcode, with an accumulator-free record, since a load answers
/// no accumulator).
pub(crate) const fn name_row<const FLAG: u8>(load: quench_runtime::staged::NameLoad) -> LaneRow {
    match load {
        quench_runtime::staged::NameLoad::Read => {
            lane_row!(generated_row; quench_runtime::bytecode::index::LOAD_NAME, ACC_NONE, FLAG, false)
        }
        quench_runtime::staged::NameLoad::Call => {
            lane_row!(generated_row; quench_runtime::bytecode::index::LOAD_NAME_CALL, ACC_NONE, FLAG, false)
        }
        quench_runtime::staged::NameLoad::Typeof => {
            lane_row!(generated_row; quench_runtime::bytecode::index::LOAD_NAME_TYPEOF, ACC_NONE, FLAG, false)
        }
    }
}

/// Where a by-name load's row leaves when its binding does not answer it: the first run (and a
/// native's, which is resolved again) resolves the name (`load_name_resolve_miss`); a global's
/// read takes its refresh (`global_name_refresh_miss`); an undefined or intrinsic read takes
/// the general path, which the lane exits to.
pub(super) const fn name_load_miss<const FLAG: u8>(
    load: quench_runtime::staged::NameLoad,
) -> LaneRow {
    match load {
        quench_runtime::staged::NameLoad::Read => {
            name_miss_kind::<FLAG, { super::super::LOAD_NAME }>()
        }
        quench_runtime::staged::NameLoad::Call => {
            name_miss_kind::<FLAG, { super::super::LOAD_NAME_CALL }>()
        }
        quench_runtime::staged::NameLoad::Typeof => {
            name_miss_kind::<FLAG, { super::super::LOAD_NAME_TYPEOF }>()
        }
    }
}

/// `name_load_miss` for the by-name load of kind `KIND`.
pub(super) const fn name_miss_kind<const FLAG: u8, const KIND: u8>() -> LaneRow {
    match FLAG {
        FLAG_NAME_GLOBAL | FLAG_NAME_LEXICAL => {
            lane_row!(super::super::global_name_refresh_miss::<KIND, false>; KIND, false)
        }
        FLAG_NAME_GLOBAL_SCOPED => {
            lane_row!(super::super::global_name_refresh_miss::<KIND, true>; KIND, true)
        }
        FLAG_NAME_UNDEFINED | FLAG_NAME_INTRINSIC | FLAG_SCOPE => {
            lane_row!(super::super::exit_lane)
        }
        FLAG_PROBE => super::super::probe_handler::<KIND>(),
        _ => lane_row!(super::super::load_name_resolve_miss::<KIND>; KIND),
    }
}

/// The generated row of opcode `OP` at `ACC` and `FLAG` for a program whose key rule is `typed`
/// (`KeyRule::TypedValue`): an install edge reads the program's key rule once and names the instance here.
pub(crate) const fn row_for_keys<const OP: u16, const ACC: u8, const FLAG: u8>(
    typed: bool,
) -> LaneRow {
    if typed {
        lane_row!(generated_row; OP, ACC, FLAG, true)
    } else {
        lane_row!(generated_row; OP, ACC, FLAG, false)
    }
}

/// The row handler of a window's by-name store (`quench_runtime::bytecode::index::STORE_NAME` at `FLAG_SCOPE`): the scope's store first.
pub(crate) const fn scoped_store_row() -> LaneRow {
    lane_row!(
        generated_row;
        quench_runtime::bytecode::index::STORE_NAME,
        ACC_NONE,
        FLAG_SCOPE, false
    )
}

/// The row handler of a window's environment-local store (`quench_runtime::bytecode::index::STORE_ENV_LOCAL`) at `FLAG`.
pub(crate) const fn scoped_local_row<const FLAG: u8>() -> LaneRow {
    lane_row!(generated_row; quench_runtime::bytecode::index::STORE_ENV_LOCAL, ACC_NONE, FLAG, false)
}

/// The row handler of a closure (`quench_runtime::bytecode::index::MAKE_CLOSURE`) in a window, at `FLAG`.
pub(crate) const fn closure_row<const FLAG: u8>() -> LaneRow {
    lane_row!(generated_row; quench_runtime::bytecode::index::MAKE_CLOSURE, ACC_NONE, FLAG, false)
}

/// Opcode `OP`'s row handler for a record of which the view proved its row's fact (`FLAG_SET`),
/// where `kind` is the plain row's (`FLAG_UNREAD`, no accumulator field): a capture access at
/// depth 0 then reads its slot without testing the depth.
pub(crate) fn row_near<const OP: u16>(kind: RowKind) -> Option<LaneRow> {
    keyed_by_kind::<OP, ACC_NONE, FLAG_UNREAD, FLAG_SET>(kind)
}

/// The `RowKind` of `generated_row::<OP, ACC, FLAG, TYPED>` without instantiating its handler.
const fn generated_row_kind<const OP: u16, const ACC: u8, const FLAG: u8, const TYPED: bool>()
-> RowKind {
    RowKind::of("generated_row", &[OP as u64, ACC as u64, FLAG as u64, TYPED as u64])
}

/// Opcode `OP`'s row at `ACC`, `TO` for the key rule (`TYPED`) its `FROM` row (`kind`) names: both key rules are
/// linked (`lane_handlers`), so the kind decides which instance continues it.
fn keyed_by_kind<const OP: u16, const ACC: u8, const FROM: u8, const TO: u8>(
    kind: RowKind,
) -> Option<LaneRow> {
    if kind == const { generated_row_kind::<OP, ACC, FROM, false>() } {
        Some(lane_row!(generated_row; OP, ACC, TO, false))
    } else if kind == const { generated_row_kind::<OP, ACC, FROM, true>() } {
        Some(lane_row!(generated_row; OP, ACC, TO, true))
    } else {
        None
    }
}

/// Whether both operand fields of record `i` are registers (their tags are the register tag, 0).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn register_operands(i: &LaneInstruction) -> bool {
    (i.b | i.c) & !quench_runtime::bytecode::REGISTER_MASK == 0
}

/// Opcode `OP`'s row at `FLAG_REGISTERS` for `kind`, its plain row's (`FLAG_UNREAD`) at any accumulator field.
pub(crate) fn registers_row<const OP: u16>(kind: RowKind) -> Option<LaneRow> {
    row_at_flag::<OP, FLAG_REGISTERS>(kind)
}

/// Whether `kind` is opcode `OP`'s generated row (`generated_row`), at any accumulator field:
/// the passes that fuse a record by its row find the row whichever field the view carried.
pub(crate) fn is_row<const OP: u16>(kind: RowKind) -> bool {
    is_row_flagged::<OP, FLAG_UNREAD>(kind)
        || is_row_flagged::<OP, FLAG_CLEAR>(kind)
        || is_row_flagged::<OP, FLAG_SET>(kind)
}

/// `is_row` at one `FLAG`, for either key rule.
pub(super) fn is_row_flagged<const OP: u16, const FLAG: u8>(kind: RowKind) -> bool {
    is_row_keyed::<OP, FLAG, false>(kind) || is_row_keyed::<OP, FLAG, true>(kind)
}

/// `is_row_flagged` for one key rule (`TYPED`).
fn is_row_keyed<const OP: u16, const FLAG: u8, const TYPED: bool>(kind: RowKind) -> bool {
    const {
        [
            generated_row_kind::<OP, ACC_NONE, FLAG, TYPED>(),
            generated_row_kind::<OP, ACC_A, FLAG, TYPED>(),
            generated_row_kind::<OP, ACC_B, FLAG, TYPED>(),
            generated_row_kind::<OP, ACC_C, FLAG, TYPED>(),
            generated_row_kind::<OP, ACC_PAIR, FLAG, TYPED>(),
        ]
    }
    .contains(&kind)
}

/// The row of a local read of a keeping activation's `arguments` binding (`kind`, a local read row's at its unread
/// flag, any accumulator) at the kept flag: `FLAG_KEPT_OBJECT` where the binding makes an object (`object`), else
/// `FLAG_KEPT_MARKER`. `None` where `kind` is no local read row's. Subsumes the forwarded and kept-object loads
/// (`lane_load_forwarded_arguments`, `lane_load_kept_arguments_object`) of the lane's hand handlers.
pub(crate) fn kept_row(kind: RowKind, object: bool) -> Option<LaneRow> {
    kept_row_of::<{ quench_runtime::bytecode::index::LOAD_LOCAL }>(kind, object).or_else(|| {
        kept_row_of::<{ quench_runtime::bytecode::index::LOAD_LOCAL_PLAIN }>(kind, object)
    })
}

/// `kept_row` for opcode `OP`'s rows.
pub(super) fn kept_row_of<const OP: u16>(kind: RowKind, object: bool) -> Option<LaneRow> {
    if object {
        row_at_flag::<OP, FLAG_KEPT_OBJECT>(kind)
    } else {
        row_at_flag::<OP, FLAG_KEPT_MARKER>(kind)
    }
}

/// Opcode `OP`'s row at `FLAG` for the accumulator field its unread row (`kind`'s) carries: the
/// kept rows (`kept_row_of`), the registers rows (`registers_row`) and a window's count rows.
pub(crate) fn row_at_flag<const OP: u16, const FLAG: u8>(kind: RowKind) -> Option<LaneRow> {
    row_at_flag_keyed::<OP, FLAG, false>(kind).or_else(|| row_at_flag_keyed::<OP, FLAG, true>(kind))
}

/// The accumulator projection shared by initial dispatch and subsequent flag rewrites.
pub(crate) const fn accumulator_rows<const OP: u16, const FLAG: u8, const TYPED: bool>()
-> [LaneRow; ACC_POSITIONS] {
    [
        lane_row!(generated_row; OP, ACC_NONE, FLAG, TYPED),
        lane_row!(generated_row; OP, ACC_A, FLAG, TYPED),
        lane_row!(generated_row; OP, ACC_B, FLAG, TYPED),
        lane_row!(generated_row; OP, ACC_C, FLAG, TYPED),
        lane_row!(generated_row; OP, ACC_PAIR, FLAG, TYPED),
    ]
}

/// `row_at_flag` for one key rule (`TYPED`).
fn row_at_flag_keyed<const OP: u16, const FLAG: u8, const TYPED: bool>(
    kind: RowKind,
) -> Option<LaneRow> {
    let unread: [RowKind; ACC_POSITIONS] = const {
        [
            generated_row_kind::<OP, ACC_NONE, FLAG_UNREAD, TYPED>(),
            generated_row_kind::<OP, ACC_A, FLAG_UNREAD, TYPED>(),
            generated_row_kind::<OP, ACC_B, FLAG_UNREAD, TYPED>(),
            generated_row_kind::<OP, ACC_C, FLAG_UNREAD, TYPED>(),
            generated_row_kind::<OP, ACC_PAIR, FLAG_UNREAD, TYPED>(),
        ]
    };
    let kept = accumulator_rows::<OP, FLAG, TYPED>();
    unread
        .iter()
        .position(|&unread_kind| unread_kind == kind)
        .map(|position| kept[position])
}
/// Whether opcode index `op` runs its jumps by row (`jumps_by_row`).
fn jumps_by_row_at(op: u16) -> bool {
    Op::from_index(usize::from(op)).is_some_and(jumps_by_row)
}

/// Whether `kind` is opcode `op`'s plain row in any direction, read from its image (`RowKind::leaf`): its jump
/// row, where `op` jumps by row; else its value row with no accumulator field at an unread, clear or set flag.
pub(crate) fn plain_row(kind: RowKind, op: u16) -> bool {
    use quench_runtime::vm::engine_types::LeafRow;
    match kind.leaf() {
        Some(LeafRow::Jump {
            op: row,
            flag: FLAG_UNREAD,
            ..
        }) => row == op && jumps_by_row_at(op),
        Some(LeafRow::Generated {
            op: row,
            acc: ACC_NONE,
            flag: FLAG_UNREAD | FLAG_CLEAR | FLAG_SET,
        }) => row == op && !jumps_by_row_at(op),
        _ => false,
    }
}

/// Whether `kind` is a plain backward jump row (`plain_row` of its opcode, taken backward).
pub(super) fn jump_row_backward(kind: RowKind) -> bool {
    use quench_runtime::vm::engine_types::LeafRow;
    matches!(
        kind.leaf(),
        Some(LeafRow::Jump {
            backward: true,
            flag: FLAG_UNREAD,
            ..
        })
    )
}

/// Opcode `OP`'s steady row for a register pair no accumulator stands for (`specialize_register_operands`):
/// an int32 pair is decided here, once, and the row steps with it proved, so the step holds no call-out,
/// no operand note and no stack frame. Any other pair runs the `FLAG_REGISTERS` row, which the step here
/// has not reached.
pub(crate) fn int_pair_row<const OP: u16>(kind: RowKind) -> Option<LaneRow> {
    let registers = const { generated_row_kind::<OP, ACC_NONE, FLAG_REGISTERS, false>() };
    let typed = const { generated_row_kind::<OP, ACC_NONE, FLAG_REGISTERS, true>() };
    (kind == registers || kind == typed).then_some(lane_row!(int_pair_steady_row::<OP>; OP))
}

/// The register pair's Number step, or `None` where the generated row takes the record.
fn int_pair_steady_step<const OP: u16>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<Resumed> {
    if !int_pair_operands(r, i) {
        return None;
    }
    let fields = LaneFields::<OP, FLAG_REGISTERS>(i);
    let operation = fields.decode()?;
    let step = if const { operator_frame_row(LaneFields::<OP, FLAG_REGISTERS>::OPCODE) } {
        let mut frame = operator_frame::<OP, ACC_NONE>(cx, r, ip, view, false);
        frame.general = false;
        frame.operands_int = true;
        frame.step::<OP>(operation)
    } else {
        let mut frame = row_frame::<OP, ACC_NONE, FLAG_REGISTERS>(cx, r, ip, i, view);
        frame.operators = None;
        frame.operands_int = true;
        step_row::<OP, _>(&mut read_stage(cx), &mut frame, operation)
    };
    match step {
        Step::Value(value) => Some(int_pair_result::<OP>(
            r,
            ip,
            i,
            view,
            Value::from_bits(value),
        )),
        Step::Control(_) | Step::Unresolved => None,
    }
}

/// Whether both operand registers of the record hold an int32, as the miss test reads them.
fn int_pair_operands(r: Registers, i: &LaneInstruction) -> bool {
    // SAFETY: the record's operands are registers (`register_operands`), and a record whose result
    // carries flags holds the general step from its edge on (`derive_lane_view`).
    unsafe {
        std::hint::assert_unchecked(register_operands(i));
        std::hint::assert_unchecked(i.a <= quench_runtime::bytecode::REGISTER_MASK);
    }
    let edge = quench_facts::fact_edge::FactEdge::at(quench_facts::fact_edge::EdgeEvent::Miss);
    r.int(Register::from_raw(i.b), &edge).is_some()
        && r.int(Register::from_raw(i.c), &edge).is_some()
}

/// The register pair's Number result, written to its record's result register where the row writes one,
/// and the row's successor carrying it.
fn int_pair_result<const OP: u16>(
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    result: Value,
) -> Resumed {
    if const { !quench_runtime::staged::row_writes_result(LaneFields::<OP, FLAG_REGISTERS>::OPCODE) }
    {
        r.set(Register::from_raw(i.a), result);
    }
    Resumed::At(
        r,
        following(ip),
        Carried {
            acc: Slot::of(result),
            ..view
        },
    )
}

miss_projection! { @raw
    /// `int_pair_row`'s handler.
    pub(crate) fn int_pair_steady_row<OP: u16>(cx, r, ip, i, view)
        chain [ let Some(resumed) = int_pair_steady_step::<OP>(cx, r, ip, i, view), else sibling!(generated_row!(OP, ACC_NONE, FLAG_REGISTERS, false)); resume resumed ]
}
