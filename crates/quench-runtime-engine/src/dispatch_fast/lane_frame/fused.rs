//! The fusion handlers: a `FUSED_ROWS` pair or a `FUSED_CHAINS` run as one record, and the passes that
//! install them (`fuse_rows`, `fuse_chains`). A child of `lane_frame`, so its monomorphized records
//! land in their own codegen unit and only the lane's build instantiates them (`derive_lane_view`).

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The word a row's double result publishes where it may stay raw (`raw_result`): its raw bits, except a
/// NaN, which keeps the canonical form `LaneFrame::write` gives it (its raw bits could fall in the boxed
/// values' tag space).
#[inline(always)]
fn raw_word(raw: bool, value: u64) -> Value {
    let double = f64::from_bits(value);
    if raw && double.is_nan() {
        Value::number(double)
    } else {
        Value::from_bits(value)
    }
}

/// The last row of a pair or chain. Only its opcode and direction vary.
macro_rules! fused_jump {
    ($op:ident, $cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident, $backward:ident, $operation:ident $(, $head:ident, $state:ident, $repeat:expr)?) => {{
        let result = project_jump::<$op>($cx, $r, $ip, $backward, $view, || {
            let mut stage = Concrete::new(std::ptr::null());
            let mut frame = row_frame::<$op, ACC_NONE, FLAG_UNREAD>($cx, $r, $ip, $i, $view);
            step_row::<$op, _>(&mut stage, &mut frame, $operation)
        });
        let Some(resumed) = result else {
            if $backward {
                sibling!(const { jump_row_miss::<true>(LaneFields::<$op>::OPCODE) }, $r, $ip, $view)
            } else {
                sibling!(const { jump_row_miss::<false>(LaneFields::<$op>::OPCODE) }, $r, $ip, $view)
            }
        };
        // Close a chain only after the normal edge has accounted for fuel and
        // safepoints. A miss, exit or different target retains its continuation.
        $(if let Resumed::At(registers, target, carried) = resumed
            && target == $head
        {
            $repeat;
            $state = (registers, carried);
            continue;
        })?
        resume!($cx, resumed)
    }};
}

sharded_handler! { view_handler, fused_rows_shards, fused_rows_handler, [A, B];
    /// Two adjacent rows as one record, generated from their staged rows (`staged::FUSED_ROWS`):
    /// row `A` steps over this record, then row `B` over the next one, with no dispatch between
    /// them. Neither row is written for the pair: each is its own row's decode and step, so the
    /// pair is the composition the specializer would make (Futamura). Only this record changes;
    /// the next keeps its own row for jumps into it. A miss of `A` takes `A`'s miss here; a miss
    /// of `B` takes `B`'s at the next record, after `A`'s effects, as two records would.
    /// `BACKWARD` is read only where `B` is a branch table (its entry edges, which no distance gives);
    /// any other jump `B` reads its direction from the record's `mode` (`MODE_BACKWARD`, which the
    /// installer set from the jump's distance), so `fused_row` names one record for both directions.
    /// `FAMILY` is the pair's step family (`FUSED_PLAIN` or `FUSED_WINDOW`); its settings
    /// are bits of the record's `mode` word, read at run time: `MODE_DEAD_FIRST` skips `A`'s register
    /// write (installed only where liveness proves `A`'s register dead and `B` does not name it);
    /// `raw_bit(0)` keeps `A`'s double result as its bits (`LaneFrame::raw_result`), which `B`, a Number
    /// operator, reads as its operand; `MODE_RAW_OUT` keeps `B`'s own double result raw for the next record.
    #[inline(never)]
    pub(crate) fn fused_rows<A: u16, B: u16, BACKWARD: bool, FAMILY: u8>(cx, r, ip, i, view) {
        // Both rows of the pair come from one program: `A`'s opcode names the view its records
        // are dispatched from (`row_context`).
        let cx: *mut LaneContext = row_context::<A>(cx);
        // The settings word of this record (the pair's head), read before `B`'s record is named.
        let mode = i.mode;
        // Row `A` at flag `$flag`: a flagged row (`LaneFields::FLAG_ROLE`) reads its flag here,
        // from the record, rather than requickening (`generated_row`).
        macro_rules! step_a { ($flag:expr) => {{
            let mut stage = if const { matches!(LaneFields::<A>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Names)) } {
                Concrete::for_properties(unsafe { vm(cx) }.heap_reads().property_tables())
            } else { Concrete::new(std::ptr::null()) };
            let mut frame = row_frame::<A, ACC_NONE, { $flag }>(cx, r, ip, i, view);
            let raw_result = mode & quench_runtime::staged::raw_bit(0) != 0;
            frame.raw_result = raw_result;
            let fields = LaneFields::<A>(i);
            let Some(operation) = fields.decode() else { sibling!(general_step_in_lane, r, ip, view) };
            match step_row::<A, _>( &mut stage, &mut frame, operation) {
                Step::Value(value) => {
                    if const { !quench_runtime::staged::row_writes_result(LaneFields::<A>::OPCODE) } && mode & quench_runtime::staged::MODE_DEAD_FIRST == 0 {
                        r.set(i.a, raw_word(raw_result, value));
                    }
                }
                Step::Control(_) | Step::Unresolved => sibling!(const { row_miss::<{ $flag }>(LaneFields::<A>::OPCODE) }.dispatch(), r, ip, view),
            }
        }}; }
        if const { quench_runtime::staged::element_write_family(LaneFields::<A>::OPCODE) } {
            span_store!(A, cx, r, ip, i, view);
        } else if LaneFields::<A>::FLAG_ROLE {
            if i.imm() != 0 { step_a!(FLAG_SET) } else { step_a!(FLAG_CLEAR) }
        } else if const { FAMILY == quench_runtime::staged::FUSED_WINDOW } {
            step_a!(FLAG_WINDOW)
        } else {
            step_a!(FLAG_UNREAD)
        }
        // `B` over the next record; it reads registers (no accumulator), which `A` wrote.
        let ip = following(ip);
        // SAFETY: the next record of the running view.
        let i = unsafe { &*ip };
        let fields = LaneFields::<B>(i);
        if const { jumps_by_row(LaneFields::<B>::OPCODE) } {
            let Some(operation) = fields.decode() else { sibling!(general_step_in_lane, r, ip, view) };
            // The jump's direction: a branch table's is its `BACKWARD` (entry edges); any other jump's is the record's `MODE_BACKWARD`.
            let backward = if const { quench_runtime::staged::wasm_branch_table(LaneFields::<B>::OPCODE) } { BACKWARD } else { mode & quench_runtime::staged::MODE_BACKWARD != 0 };
            fused_jump!(B, cx, r, ip, i, view, backward, operation)
        }
        macro_rules! step_b { ($flag:expr) => {{
            let fields = LaneFields::<B, { $flag }>(i);
            let Some(operation) = fields.decode() else { sibling!(general_step_in_lane, r, ip, view) };
            let mut stage = if const { matches!(LaneFields::<B>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Names)) } {
                Concrete::for_properties(unsafe { vm(cx) }.heap_reads().property_tables())
            } else { Concrete::new(std::ptr::null()) };
            let mut frame = row_frame::<B, ACC_NONE, { $flag }>(cx, r, ip, i, view);
            // `B` is the last link: its double result stays raw where the next record reads it (`MODE_RAW_OUT`).
            let raw_result = mode & quench_runtime::staged::MODE_RAW_OUT != 0;
            frame.raw_result = raw_result;
            match step_row::<B, _>(&mut stage, &mut frame, operation) {
                Step::Value(value) => {
                    if const { !quench_runtime::staged::row_writes_result(LaneFields::<B>::OPCODE) } {
                        r.set(i.a, raw_word(raw_result, value));
                    }
                    if const { row_produces(LaneFields::<B>::OPCODE) } {
                        // A raw result's NaN keeps its canonical form, as `LaneFrame::write` gives it (`raw_word`).
                        let acc = raw_word(raw_result, value);
                        next!(cx, r, following(ip), Carried { acc: Slot::of(acc), ..view })
                    }
                    next!(cx, r, following(ip), view)
                }
                Step::Control(_) | Step::Unresolved => sibling!(const { row_miss::<{ $flag }>(LaneFields::<B>::OPCODE) }.dispatch(), r, ip, view),
            }
        }}; }
        if const { quench_runtime::staged::element_write_family(LaneFields::<B>::OPCODE) } {
            span_store!(B, cx, r, ip, i, view, passes::stored_kind(mode));
            if const { quench_runtime::staged::loads_constant(LaneFields::<A>::OPCODE) } {
                // SAFETY: only the installer of this pair writes these mode bits.
                if let Some(plan) = unsafe { quench_runtime::staged::affine_store::AffineStore::installed(mode) } {
                    affine_store::<B>(cx, r, ip, i, view, plan);
                }
            }
            next!(cx, r, following(ip), view)
        } else if LaneFields::<B>::FLAG_ROLE {
            if i.imm() != 0 { step_b!(FLAG_SET) } else { step_b!(FLAG_CLEAR) }
        } else if const { FAMILY == quench_runtime::staged::FUSED_WINDOW } {
            step_b!(FLAG_WINDOW)
        } else {
            step_b!(FLAG_UNREAD)
        }
    }
}

sharded_handler! { view_handler, chain_rows_shards, chain_rows_handler, [L0, L1, L2, L3];
    /// Three or four adjacent rows as one record, generated from their staged rows
    /// (`staged::FUSED_CHAINS`): each link is its row's own decode and step over its record,
    /// with no dispatch between links, as `fused_rows` does for two. A link's miss takes its
    /// row's miss at its own record, after the earlier links' effects, as separate records
    /// would. Only the last link may be a jump (its direction is the record's `MODE_BACKWARD`). `L3` is
    /// `staged::NO_LINK` for a three-link chain. `FAMILY` is the chain's step family (`FUSED_PLAIN` or
    /// `FUSED_WINDOW`). The head record's `mode` word holds the raw mask: bit `k` (`raw_bit`) keeps link `k`'s
    /// double result raw (`LaneFrame::raw_result`), which the next link reads as its operand or key.
    #[inline(never)]
    pub(crate) fn chain_rows<L0: u16, L1: u16, L2: u16, L3: u16, FAMILY: u8>(cx, r, ip, i, view) {
        // Every link of the chain comes from one program: `L0`'s opcode names the view.
        let cx: *mut LaneContext = row_context::<L0>(cx);
        // The head record's settings word, read before the links name their own records.
        let mode = i.mode;
        let head = ip;
        let mut state = (r, view);
        loop {
            let (r, view) = state;
            // Each macro takes its link's record (`$ip`, `$i`) as arguments: a `macro_rules!` body's own
            // `ip` and `i` would name the head record's (the handler's parameters, which its definition
            // sees), not the link's that the `let`s below shadow them with.
            // Link `$k` at flag `$flag`; its double result is raw where `mode`'s raw mask has bit `$k`.
            macro_rules! link_flag { ($ip:ident, $i:ident, $L:ident, $k:literal, $flag:expr) => {{
                let fields = LaneFields::<$L, { $flag }>($i);
                let Some(operation) = fields.decode() else { sibling!(general_step_in_lane, r, $ip, view) };
                let mut stage = if const { matches!(LaneFields::<$L>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Names)) } {
                    Concrete::for_properties(unsafe { vm(cx) }.heap_reads().property_tables())
                } else { Concrete::new(std::ptr::null()) };
                let mut frame = row_frame::<$L, ACC_NONE, { $flag }>(cx, r, $ip, $i, view);
                let raw_result = mode & quench_runtime::staged::raw_bit($k) != 0;
                frame.raw_result = raw_result;
                match step_row::<$L, _>(&mut stage, &mut frame, operation) {
                    Step::Value(value) => {
                        if const { !quench_runtime::staged::row_writes_result(LaneFields::<$L>::OPCODE) } {
                            r.set($i.a, raw_word(raw_result, value));
                        }
                    }
                    Step::Control(_) | Step::Unresolved => sibling!(const { row_miss::<{ $flag }>(LaneFields::<$L>::OPCODE) }.dispatch(), r, $ip, view),
                }
            }}; }
            macro_rules! value_link { ($ip:ident, $i:ident, $L:ident, $k:literal) => {
                if const { quench_runtime::staged::element_write_family(LaneFields::<$L>::OPCODE) } {
                    span_store!($L, cx, r, $ip, $i, view,
                        if $k == 1 { passes::stored_kind(mode) } else { None });
                } else if LaneFields::<$L>::FLAG_ROLE {
                    if $i.imm() != 0 { link_flag!($ip, $i, $L, $k, FLAG_SET) } else { link_flag!($ip, $i, $L, $k, FLAG_CLEAR) }
                } else {
                    if const { FAMILY == quench_runtime::staged::FUSED_WINDOW } { link_flag!($ip, $i, $L, $k, FLAG_WINDOW) } else { link_flag!($ip, $i, $L, $k, FLAG_UNREAD) }
                }
            }; }
            macro_rules! last_flag { ($ip:ident, $i:ident, $L:ident, $flag:expr) => {{
                let fields = LaneFields::<$L, { $flag }>($i);
                let Some(operation) = fields.decode() else { sibling!(general_step_in_lane, r, $ip, view) };
                let mut stage = if const { matches!(LaneFields::<$L>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Names)) } {
                    Concrete::for_properties(unsafe { vm(cx) }.heap_reads().property_tables())
                } else { Concrete::new(std::ptr::null()) };
                let mut frame = row_frame::<$L, ACC_NONE, { $flag }>(cx, r, $ip, $i, view);
                // The last link's double result stays raw where the next record reads it (`CHAIN_RAW_OUT`, `MODE_RAW_OUT`).
                let raw_result = mode & quench_runtime::staged::MODE_RAW_OUT != 0;
                frame.raw_result = raw_result;
                match step_row::<$L, _>(&mut stage, &mut frame, operation) {
                    Step::Value(value) => {
                        if const { !quench_runtime::staged::row_writes_result(LaneFields::<$L>::OPCODE) } {
                            r.set($i.a, raw_word(raw_result, value));
                        }
                        if const { row_produces(LaneFields::<$L>::OPCODE) } {
                            // A raw result's NaN keeps its canonical form, as `LaneFrame::write` gives it (`raw_word`).
                            let acc = raw_word(raw_result, value);
                            next!(cx, r, following($ip), Carried { acc: Slot::of(acc), ..view })
                        }
                        next!(cx, r, following($ip), view)
                    }
                    Step::Control(_) | Step::Unresolved => sibling!(const { row_miss::<{ $flag }>(LaneFields::<$L>::OPCODE) }.dispatch(), r, $ip, view),
                }
            }}; }
            macro_rules! last_link { ($ip:ident, $i:ident, $L:ident) => {{
                let fields = LaneFields::<$L>($i);
                if const { jumps_by_row(LaneFields::<$L>::OPCODE) } {
                    let Some(operation) = fields.decode() else { sibling!(general_step_in_lane, r, $ip, view) };
                    // A chain's last link is never a branch table, so its direction is the record's `MODE_BACKWARD`.
                    let backward = mode & quench_runtime::staged::MODE_BACKWARD != 0;
                    fused_jump!($L, cx, r, $ip, $i, view, backward, operation, head, state,
                        if const { L3 == quench_runtime::staged::NO_LINK
                            && quench_runtime::staged::loads_constant(LaneFields::<L0>::OPCODE)
                            && quench_runtime::staged::element_write_family(LaneFields::<L1>::OPCODE)
                        } {
                            repeat_store::<L0, L1>(cx, r, head, view, operation);
                        })
                }
                if const { quench_runtime::staged::element_write_family(LaneFields::<$L>::OPCODE) } {
                    span_store!($L, cx, r, $ip, $i, view);
                    next!(cx, r, following($ip), view)
                } else if LaneFields::<$L>::FLAG_ROLE {
                    if $i.imm() != 0 { last_flag!($ip, $i, $L, FLAG_SET) } else { last_flag!($ip, $i, $L, FLAG_CLEAR) }
                } else {
                    if const { FAMILY == quench_runtime::staged::FUSED_WINDOW } { last_flag!($ip, $i, $L, FLAG_WINDOW) } else { last_flag!($ip, $i, $L, FLAG_UNREAD) }
                }
            }}; }
            value_link!(ip, i, L0, 0);
            let ip = following(ip);
            // SAFETY: the next record of the running view (the chain's install checked its length).
            let i = unsafe { &*ip };
            value_link!(ip, i, L1, 1);
            let ip = following(ip);
            // SAFETY: as above. Each link names its own record: a macro body sees only the bindings
            // in scope where it was defined, so the record is passed in, not shadowed.
            let i = unsafe { &*ip };
            if const { L3 == quench_runtime::staged::NO_LINK } {
                last_link!(ip, i, L2)
            } else {
                value_link!(ip, i, L2, 2);
                let ip = following(ip);
                let i = unsafe { &*ip };
                last_link!(ip, i, L3)
            }
        }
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
    let mut stage = Concrete::new(std::ptr::null());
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
    let mut stage = Concrete::new(std::ptr::null());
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
            lane_row!(fused_rows; A, B, true, FAMILY)
        } else {
            lane_row!(fused_rows; A, B, false, FAMILY)
        }
    } else {
        lane_row!(fused_rows; A, B, false, FAMILY)
    }
}

#[path = "fused/passes.rs"]
mod passes;
#[cfg(feature = "lane")]
pub(crate) use passes::{fuse_chains, fuse_rows};
