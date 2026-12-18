//! The fusion handlers: a `FUSED_ROWS` pair or a `FUSED_CHAINS` run as one record, and the passes that
//! install them (`fuse_rows`, `fuse_chains`). A child of `lane_frame`, so its monomorphized records
//! land in their own codegen unit and only the lane's build instantiates them (`derive_lane_view`).
//!
//! A fused record is the `seq` of its leaves, typed: `Then<L, Rest>` runs leaf `L` as a value link and then
//! `Rest`, and `Last<L>` runs the run's last leaf, which may be a jump. A pair is `Then<A, Last<B>>`; a chain is
//! the fold of its links. Every leaf takes its own row's step (`step_row`), so no row is written again here.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The word a row's double result publishes where it may stay raw (`raw_result`): its raw bits, except a
/// NaN, which keeps the canonical form `LaneFrame::write` gives it (its raw bits could fall in the boxed
/// values' tag space).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn raw_word(raw: bool, value: u64) -> Value {
    let double = f64::from_bits(value);
    if raw && double.is_nan() {
        Value::number(double)
    } else {
        Value::from_bits(value)
    }
}

/// What the links of one fused record share: the lane context, the head record's registers and carried view, and
/// its settings word (`mode`: the dead-first, raw and direction bits).
struct Head {
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
    mode: u64,
    first: Ip,
}

impl Head {
    /// Only a Number operator can receive a raw link from the installer. Specialize
    /// this fact before consulting the record, for internal links and the result alike.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn raw_result<const L: u16>(&self, bit: u64) -> bool {
        LaneFields::<L>::OPCODE.keeps_raw_number() && self.mode & bit != 0
    }
}

/// Where a fused record's run leaves: on at the record `ip` with `carried`, as a resumed jump, or at a leaf's miss
/// (its row's miss at the leaf's record `ip`, after the earlier links' effects).
enum SeqFlow {
    Next(Ip, Carried),
    Resumed(Resumed),
    Miss(Handler, Ip),
}

/// The `seq` of a fused record's leaves, typed (see the module docs).
trait Seq {
    /// Runs this run from the record `ip`: `link` is its position in the record (its raw bit), `FAMILY` the record's
    /// step family and `BACKWARD` the direction a branch table's last leaf takes.
    fn run<const FAMILY: u8, const BACKWARD: bool>(head: &Head, ip: Ip, link: u8) -> SeqFlow;
}

/// Leaf `L` then `Rest`: `L` as a value link, then the rest of the run at the following record.
struct Then<const L: u16, Rest>(std::marker::PhantomData<Rest>);

/// The run's last leaf `L`, which may be a jump (`jumps_by_row`).
struct Last<const L: u16>;

/// Runs the run `S` from the record `ip`, as the head record's family and direction.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn run_seq<S: Seq, const FAMILY: u8, const BACKWARD: bool>(head: &Head, ip: Ip) -> SeqFlow {
    S::run::<FAMILY, BACKWARD>(head, ip, 0)
}

/// The fused head has no key policy of its own. Project the protocol of the
/// original store site only when the store needs it, just as an unfused leaf does.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn store_leaf<const L: u16>(head: &Head, ip: Ip, i: &LaneInstruction) -> Result<(), Handler> {
    span_store::<L>(head.cx, head.r, ip, i, head.view, stored_kind(head, ip), rests_on_ordinary(i), || {
        crate::dispatch_fast::quickening::field_site_at(head.cx, ip).typed()
    })
}

/// Leaf `L` at the record `ip` as a value link (`value_leaf`): its flag is its family's (a window's at
/// `FLAG_WINDOW`), its raw result the `raw` bit of the head's settings.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn value_leaf<const L: u16, const FAMILY: u8>(head: &Head, ip: Ip, raw: u64) -> Result<(), Handler> {
    // SAFETY: the record `ip` of the running view (the install checked the record count).
    let i = unsafe { &*ip };
    if const { quench_runtime::staged::element_write_family(LaneFields::<L>::OPCODE) } {
        return store_leaf::<L>(head, ip, i);
    }
    if LaneFields::<L>::FLAG_ROLE {
        if i.imm() != 0 {
            value_at::<L, FLAG_SET>(head, ip, raw)
        } else {
            value_at::<L, FLAG_CLEAR>(head, ip, raw)
        }
    } else if const { FAMILY == quench_runtime::staged::FUSED_WINDOW } {
        value_at::<L, FLAG_WINDOW>(head, ip, raw)
    } else {
        value_at::<L, FLAG_UNREAD>(head, ip, raw)
    }
}

/// Composing a read must retain access to the lane's array storage proof.
/// Like a fused store, an indexed leaf requests the span from the frame.
/// The proof owner decides its lifetime across mutations and calls.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn value_frame<const L: u16, const FLAG: u8>(
    head: &Head,
    ip: Ip,
    i: &LaneInstruction,
) -> LaneFrame<ACC_NONE> {
    if const { quench_runtime::staged::element_read_family(LaneFields::<L>::OPCODE) } {
        row_frame::<L, ACC_NONE, FLAG_SET>(head.cx, head.r, ip, i, head.view)
    } else {
        row_frame::<L, ACC_NONE, FLAG>(head.cx, head.r, ip, i, head.view)
    }
}

/// `value_leaf` at its flag `FLAG`: a value row's step, its result written to its register unless the head's dead-first
/// bit skips it. A miss or a control other than a value is `Err` with its row's miss.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn value_at<const L: u16, const FLAG: u8>(head: &Head, ip: Ip, raw: u64) -> Result<(), Handler> {
    // SAFETY: as `value_leaf`.
    let i = unsafe { &*ip };
    let Some(operation) = LaneFields::<L, FLAG>(i).decode() else {
        return Err(general_step_in_lane as Handler);
    };
    let mut stage = read_stage(head.cx);
    let mut frame = value_frame::<L, FLAG>(head, ip, i);
    let raw_result = head.raw_result::<L>(raw);
    frame.raw_result = raw_result;
    match step_row::<L, _>(&mut stage, &mut frame, operation) {
        Step::Value(value) => {
            if const { !quench_runtime::staged::row_writes_result(LaneFields::<L>::OPCODE) }
                && (ip != head.first || head.mode & quench_runtime::staged::MODE_DEAD_FIRST == 0)
            {
                head.r.set(Register::from_raw(i.a), raw_word(raw_result, value));
            }
            Ok(())
        }
        Step::Control(_) | Step::Unresolved => Err(value_miss::<L, FLAG>(head, ip)),
    }
}

/// Where value link `L` at the record `ip` leaves: its record's own miss. An element read past its dense arm takes the
/// element row's host read (`get_index_miss_in_lane`, under the site's key rule), as the record's own row would,
/// rather than the general step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn value_miss<const L: u16, const FLAG: u8>(head: &Head, ip: Ip) -> Handler {
    if const { !quench_runtime::staged::element_read_family(LaneFields::<L>::OPCODE) } {
        return const { row_miss::<FLAG>(LaneFields::<L>::OPCODE) }.dispatch();
    }
    element_read_miss(head.cx, ip)
}

/// The element row's host read for the element read record `ip` under its site's key rule (`value_miss`), out of the
/// links' hot code.
#[cold]
#[inline(never)]
fn element_read_miss(cx: *mut LaneContext, ip: Ip) -> Handler {
    if crate::dispatch_fast::quickening::field_site_at(cx, ip).typed() {
        crate::dispatch_fast::miss_handlers::get_index_miss_in_lane::<true> as Handler
    } else {
        crate::dispatch_fast::miss_handlers::get_index_miss_in_lane::<false> as Handler
    }
}

impl<const L: u16, Rest: Seq> Seq for Then<L, Rest> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn run<const FAMILY: u8, const BACKWARD: bool>(head: &Head, ip: Ip, link: u8) -> SeqFlow {
        match value_leaf::<L, FAMILY>(head, ip, quench_runtime::staged::raw_bit(link)) {
            Err(miss) => SeqFlow::Miss(miss, ip),
            Ok(()) => Rest::run::<FAMILY, BACKWARD>(head, following(ip), link + 1),
        }
    }
}

impl<const L: u16> Seq for Last<L> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn run<const FAMILY: u8, const BACKWARD: bool>(head: &Head, ip: Ip, _link: u8) -> SeqFlow {
        if const { jumps_by_row(LaneFields::<L>::OPCODE) } {
            return last_jump::<L, BACKWARD>(head, ip);
        }
        // SAFETY: as `value_leaf`.
        let i = unsafe { &*ip };
        if const { quench_runtime::staged::element_write_family(LaneFields::<L>::OPCODE) } {
            return match store_leaf::<L>(head, ip, i) {
                Ok(()) => SeqFlow::Next(following(ip), head.view),
                Err(miss) => SeqFlow::Miss(miss, ip),
            };
        }
        if LaneFields::<L>::FLAG_ROLE {
            if i.imm() != 0 {
                last_at::<L, FLAG_SET>(head, ip)
            } else {
                last_at::<L, FLAG_CLEAR>(head, ip)
            }
        } else if const { FAMILY == quench_runtime::staged::FUSED_WINDOW } {
            last_at::<L, FLAG_WINDOW>(head, ip)
        } else {
            last_at::<L, FLAG_UNREAD>(head, ip)
        }
    }
}

/// The run's last leaf `L` as a jump (`jumps_by_row`): its target, or its fall-through, carried on as the jump's result.
/// A branch table reads `BACKWARD` (its entry edges); any other jump reads the head's `MODE_BACKWARD`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn last_jump<const L: u16, const BACKWARD: bool>(head: &Head, ip: Ip) -> SeqFlow {
    // SAFETY: as `value_leaf`.
    let i = unsafe { &*ip };
    let Some(operation) = LaneFields::<L>(i).decode() else {
        return SeqFlow::Miss(general_step_in_lane as Handler, ip);
    };
    let mut stage = read_stage(head.cx);
    let backward = if const { quench_runtime::staged::wasm_branch_table(LaneFields::<L>::OPCODE) } {
        BACKWARD
    } else {
        head.mode & quench_runtime::staged::MODE_BACKWARD != 0
    };
    let carried = match admit_jump::<L>(head.cx, ip, backward, head.view) {
        Ok(carried) => carried,
        Err(resumed) => return SeqFlow::Resumed(resumed),
    };
    let mut frame = row_frame::<L, ACC_NONE, FLAG_UNREAD>(head.cx, head.r, ip, i, head.view);
    let step = step_row::<L, _>(&mut stage, &mut frame, operation);
    match finish_jump::<L>(head.cx, head.r, ip, backward, carried, step) {
        Some(resumed) => SeqFlow::Resumed(resumed),
        None => SeqFlow::Miss(
            if backward {
                jump_row_miss::<true>(LaneFields::<L>::OPCODE)
            } else {
                jump_row_miss::<false>(LaneFields::<L>::OPCODE)
            },
            ip,
        ),
    }
}

/// The run's last leaf `L` at its flag `FLAG` as a value row: its result stays raw where the head's `MODE_RAW_OUT` says,
/// and its accumulator is carried where the row produces one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn last_at<const L: u16, const FLAG: u8>(head: &Head, ip: Ip) -> SeqFlow {
    // SAFETY: as `value_leaf`.
    let i = unsafe { &*ip };
    let Some(operation) = LaneFields::<L, FLAG>(i).decode() else {
        return SeqFlow::Miss(general_step_in_lane as Handler, ip);
    };
    let mut stage = read_stage(head.cx);
    let mut frame = value_frame::<L, FLAG>(head, ip, i);
    let raw_result = head.raw_result::<L>(quench_runtime::staged::MODE_RAW_OUT);
    frame.raw_result = raw_result;
    match step_row::<L, _>(&mut stage, &mut frame, operation) {
        Step::Value(value) => {
            if const { !quench_runtime::staged::row_writes_result(LaneFields::<L>::OPCODE) } {
                head.r.set(Register::from_raw(i.a), raw_word(raw_result, value));
            }
            if const { row_produces(LaneFields::<L>::OPCODE) } {
                // A raw result's NaN keeps its canonical form, as `LaneFrame::write` gives it (`raw_word`).
                let acc = raw_word(raw_result, value);
                return SeqFlow::Next(following(ip), Carried { acc: Slot::of(acc), ..head.view });
            }
            SeqFlow::Next(following(ip), head.view)
        }
        Step::Control(_) | Step::Unresolved => SeqFlow::Miss(value_miss::<L, FLAG>(head, ip), ip),
    }
}

sharded_handler! { view_handler, fused_rows_shards, fused_rows_handler, [A, B];
    /// Only a proved relational recurrence installs `REPEAT`.
    /// Two adjacent rows as one record, generated from their staged rows (`staged::FUSED_ROWS`):
    /// `seq(A, B)` run as `Then<A, Last<B>>` (`run_seq`), with no dispatch between them. Neither row is written
    /// for the pair: each is its own row's decode and step. A miss of `A` takes `A`'s miss here; a miss of `B` takes
    /// `B`'s at the next record, after `A`'s effects, as two records would.
    /// `BACKWARD` is read only where `B` is a branch table (its entry edges); any other jump `B` reads its direction
    /// from the record's `mode` (`MODE_BACKWARD`). `FAMILY` is the pair's step family (`FUSED_PLAIN` or `FUSED_WINDOW`);
    /// its settings are bits of the record's `mode` word, read at run time (`MODE_DEAD_FIRST`, `raw_bit(0)`,
    /// `MODE_RAW_OUT`).
    #[inline(never)]
    pub(crate) fn fused_rows<A: u16, B: u16, BACKWARD: bool, FAMILY: u8, REPEAT: bool>(cx, r, ip, i, view) {
        let head = Head { cx: row_context::<A>(cx), r, view, mode: i.mode, first: ip };
        match run_seq::<Then<A, Last<B>>, FAMILY, BACKWARD>(&head, ip) {
            SeqFlow::Next(next, carried) => {
                if const { quench_runtime::staged::loads_constant(LaneFields::<A>::OPCODE)
                    && quench_runtime::staged::element_write_family(LaneFields::<B>::OPCODE) }
                {
                    let store_ip = following(ip);
                    // SAFETY: the installer owns the packed plan and the second record.
                    if let Some(plan) = unsafe { quench_runtime::staged::affine_store::AffineStore::installed(head.mode) } {
                        affine_store::<B>(head.cx, r, store_ip, unsafe { &*store_ip }, carried, plan);
                    }
                }
                if const { REPEAT && B == Op::WasmI32AddImmediate as u16 } {
                    repeat_add::<A, B>(head.cx, r, ip, carried);
                }
                next!(head.cx, r, next, carried)
            },
            SeqFlow::Resumed(Resumed::At(registers, target, carried))
                if (B == Op::CountedLoopStep as u16 && target == ip)
                    || (REPEAT && B == Op::Jump as u16) =>
            {
                repeat_add::<A, B>(head.cx, registers, ip, carried);
                next!(head.cx, registers, target, carried)
            }
            SeqFlow::Resumed(resumed) => resume!(head.cx, resumed),
            SeqFlow::Miss(handler, ip) => sibling!(handler, r, ip, view),
        }
    }
}

sharded_handler! { view_handler, chain_rows_shards, chain_rows_handler, [L0, L1, L2, L3];
    /// Three or four adjacent rows as one record, generated from their staged rows (`staged::FUSED_CHAINS`): the
    /// fold of `Then` over its links, ending in `Last` (`run_seq`). A link's miss takes its row's miss at its own
    /// record, after the earlier links' effects, as separate records would. Only the last link may be a jump (its
    /// direction is the record's `MODE_BACKWARD`). `L3` is `staged::NO_LINK` for a three-link chain. `FAMILY` is the
    /// chain's step family. The head record's `mode` word holds the raw mask: bit `k` (`raw_bit`) keeps link `k`'s
    /// double result raw, which the next link reads as its operand or key.
    #[inline(never)]
    pub(crate) fn chain_rows<L0: u16, L1: u16, L2: u16, L3: u16, FAMILY: u8>(cx, r, ip, i, view) {
        let cx = row_context::<L0>(cx);
        let mut head = Head { cx, r, view, mode: i.mode, first: ip };
        loop {
            let flow = if const { L3 == quench_runtime::staged::NO_LINK } {
                run_seq::<Then<L0, Then<L1, Last<L2>>>, FAMILY, false>(&head, ip)
            } else {
                run_seq::<Then<L0, Then<L1, Then<L2, Last<L3>>>>, FAMILY, false>(&head, ip)
            };
            match flow {
                SeqFlow::Resumed(Resumed::At(registers, target, carried)) if target == ip => {
                    if const { L3 == quench_runtime::staged::NO_LINK
                        && quench_runtime::staged::loads_constant(LaneFields::<L0>::OPCODE)
                        && quench_runtime::staged::element_write_family(LaneFields::<L1>::OPCODE) }
                    {
                        let jump = following(following(ip));
                        // SAFETY: the chain's three-link install validated every record.
                        if let Some(operation) = LaneFields::<L2>(unsafe { &*jump }).decode() {
                            repeat_store::<L0, L1>(cx, registers, ip, carried, operation);
                        }
                    }
                    head.r = registers;
                    head.view = carried;
                }
                SeqFlow::Next(next, carried) => next!(cx, head.r, next, carried),
                SeqFlow::Resumed(resumed) => resume!(cx, resumed),
                SeqFlow::Miss(handler, miss) => sibling!(handler, head.r, miss, head.view),
            }
        }
    }
}

/// The second link can inherit the first link's literal classification.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn stored_kind(head: &Head, ip: Ip) -> Option<crate::dispatch_fast::operand_feedback::OperandKinds> {
    if ip == following(head.first) { passes::stored_kind(head.mode) } else { None }
}

/// Both induction forms debit one credit per additional taken edge.
/// The comparison at the target remains responsible for the exit.
#[inline]
fn repeat_add<const BODY: u16, const LATCH: u16>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    view: Carried,
) {
    // SAFETY: the installed pair owns both adjacent records in this lane.
    let (body, latch, fuel) = unsafe { (&*ip, &*following(ip), (*cx).fuel) };
    let mut frame = row_frame::<BODY, ACC_NONE, FLAG_UNREAD>(cx, r, ip, body, view);
    let constant = |op: Operand| operand_value_in_lane(cx, r, op.0)?.as_int();
    let spent = if const { LATCH == Op::CountedLoopStep as u16 } {
        let Some(update) = LaneFields::<BODY>(body).decode() else { return };
        let Some(jump) = LaneFields::<LATCH>(latch).decode() else { return };
        jump.repeat_add(&mut read_stage(cx), &mut frame, update, constant, fuel)
    } else {
        // SAFETY: only the proved recurrence installers bind REPEAT.
        let delta = |op| {
            if const { BODY == Op::WasmI32AddImmediate as u16 } {
                Some(body.imm() as i32)
            } else {
                constant(op)
            }
        };
        let plan = unsafe { quench_runtime::staged::induction::RelationalAdd::installed(body.mode) };
        plan.and_then(|p| p.repeat(&mut read_stage(cx), &mut frame, delta, fuel))
    };
    if let Some(spent) = spent {
        // SAFETY: the proved prefix cannot call out or exceed the lane's credit.
        unsafe { (*cx).fuel = fuel - spent };
    }
}

/// Project the store's repeated continuation through the ordinary frame.
#[inline]
fn affine_store<const STORE: u16>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    plan: quench_runtime::staged::affine_store::AffineStore,
) {
    let Some(write) = LaneFields::<STORE>(i).decode() else { return };
    let mut frame = row_frame::<STORE, ACC_NONE, FLAG_SET>(cx, r, ip, i, view);
    frame.rests_ordinary = rests_on_ordinary(i);
    let mut stage = read_stage(cx);
    let constant = |op: Operand| operand_value_in_lane(cx, r, op.0)?.as_int();
    // SAFETY: the active lane has exclusive access through the whole prefix.
    let fuel = unsafe { (*cx).fuel };
    if let Some(spent) = plan.repeat(&mut stage, &mut frame, write, constant, fuel) {
        unsafe { (*cx).fuel = fuel - spent };
    }
}

/// The first traversal already published feedback and proved this exact
/// backedge. A batch only spends available fuel. The ordinary jump keeps
/// responsibility for the next safepoint and every exit.
#[inline]
fn repeat_store<const LOAD: u16, const STORE: u16>(
    cx: *mut LaneContext,
    r: Registers,
    head: Ip,
    view: Carried,
    jump: Operation<u64, ()>,
) {
    let ip = following(head);
    // SAFETY: a three-link chain owns both records and this lane's credit.
    let (load, store, fuel) = unsafe { (&*head, &*ip, (*cx).fuel) };
    let Some(load) = LaneFields::<LOAD>(load).decode() else { return };
    let Some(write) = LaneFields::<STORE>(store).decode() else { return };
    let mut frame = row_frame::<STORE, ACC_NONE, FLAG_SET>(cx, r, ip, store, view);
    frame.rests_ordinary = rests_on_ordinary(store);
    let mut stage = read_stage(cx);
    if let Some(spent) = jump.repeat_store(&mut stage, &mut frame, [load, write], fuel) {
        // SAFETY: no calls or safepoints inside the proved prefix.
        unsafe { (*cx).fuel = fuel - spent };
    }
}

/// Chain `(L0, L1, L2, L3)`'s record handler: one for both jump directions of its last link, which reads its own distance.
pub(crate) const fn chain_row<
    const L0: u16,
    const L1: u16,
    const L2: u16,
    const L3: u16,
    const FAMILY: u8,
>() -> LaneRow {
    lane_row!(chain_rows; L0, L1, L2, L3, FAMILY)
}

/// Whether `kind` is opcode `op`'s window row (`FLAG_WINDOW`): a local record of a plain slot in an
/// environment window's function, which `window_local_handler` gives its row.
pub(crate) fn is_window_row(kind: RowKind, op: u16) -> bool {
    use quench_runtime::vm::engine_types::LeafRow;
    kind.leaf() == Some(LeafRow::Generated { op, acc: ACC_NONE, flag: FLAG_WINDOW })
}

/// Opcode pair `(A, B)`'s fused record handler for `B`'s jump direction `backward`. Only a branch table
/// second row reads the direction (`fused_rows`' `BACKWARD`); any other `B` takes its own distance, so
/// both directions name one record and one instance.
pub(crate) const fn fused_row<const A: u16, const B: u16, const FAMILY: u8>(
    backward: bool,
) -> LaneRow {
    if const { quench_runtime::staged::wasm_branch_table(LaneFields::<B>::OPCODE) } {
        if backward {
            lane_row!(fused_rows; A, B, true, FAMILY, false)
        } else {
            lane_row!(fused_rows; A, B, false, FAMILY, false)
        }
    } else {
        lane_row!(fused_rows; A, B, false, FAMILY, false)
    }
}

#[path = "fused/passes.rs"]
mod passes;
pub(crate) use passes::chain_closes_at;
#[cfg(feature = "lane")]
pub(crate) use passes::{fuse_chains, fuse_rows};
