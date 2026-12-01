//! dispatch_fast: target fusion.
#![allow(unused_imports)]
use super::*;

/// The record offset of a copy-carrying run's test, past its prefix and copy records (`target_run_holds`,
/// `lone_target_handler`).
const COPY_RUN_TEST: usize = 2;
/// The records a target run's test scan reads: its prefix, copy and test (`target_test_word`).
const TEST_RUN_RECORDS: usize = 3;
/// The last of `FUSED_TARGET_PREFIX_ROWS` (`lone_copy_target_forms`, `target_test_word`).
const LAST_PREFIX_ROW: usize = 2;
/// The last of `FUSED_TARGET_ROWS` (`lone_copy_target_forms`).
const LAST_TEST_ROW: usize = 2;
/// The `FUSED_ROWS` entry of the window local's store pair before a jump (`fuse_target_backedges`).
const WINDOW_STORE_PAIR: usize = 31;
/// The first and last fixed comparison codes (`lane_frame::target_comparison`).
const FIRST_FIXED_COMPARISON: u8 = 1;
const LAST_FIXED_COMPARISON: u8 = 12;
/// The `inc_dec_test_row` of each fixed comparison code, from `FIRST_FIXED_COMPARISON` (`fixed_comparison`).
const FIXED_COMPARISON_ROWS: [Handler; LAST_FIXED_COMPARISON as usize] = [
    inc_dec_test_row::<1>(),
    inc_dec_test_row::<2>(),
    inc_dec_test_row::<3>(),
    inc_dec_test_row::<4>(),
    inc_dec_test_row::<5>(),
    inc_dec_test_row::<6>(),
    inc_dec_test_row::<7>(),
    inc_dec_test_row::<8>(),
    inc_dec_test_row::<9>(),
    inc_dec_test_row::<10>(),
    inc_dec_test_row::<11>(),
    inc_dec_test_row::<12>(),
];

/// Whether the target run holds: `PREFIX` (when there is one) at the target, `COPY` (when there is one)
/// after it, then `TEST`. With no prefix, `TEST` is the target record itself.
pub(super) fn target_run_holds<const PREFIX: u16, const COPY: u16, const TEST: u16>(
    target: *const (),
    after: &dyn Fn(usize) -> *const (),
) -> bool {
    if const { PREFIX == quench_runtime::staged::NO_LINK } {
        lane_frame::plain_row::<TEST>(target)
    } else if const { COPY == quench_runtime::staged::NO_LINK } {
        lane_frame::plain_row::<PREFIX>(target) && lane_frame::plain_row::<TEST>(after(1))
    } else {
        lane_frame::plain_row::<PREFIX>(target)
            && lane_frame::plain_row::<COPY>(after(1))
            && lane_frame::plain_row::<TEST>(after(COPY_RUN_TEST))
    }
}

/// The `FUSED_TARGET` form of the pair `(A, B)`, a back edge whose target run is `PREFIX` then `TEST`:
/// the fused record `fused_rows` makes with that run.
pub(super) fn pair_target_form<const A: u16, const B: u16, const PREFIX: u16, const TEST: u16>()
-> TargetForm {
    (
        target_run_holds::<PREFIX, { quench_runtime::staged::NO_LINK }, TEST>
            as fn(*const (), &dyn Fn(usize) -> *const ()) -> bool,
        // `B` is a jump whose direction is its distance (`fused_rows` reads `BACKWARD` only for a branch table).
        fused_rows!(
            A,
            B,
            false,
            { quench_runtime::staged::FUSED_TARGET },
            TEST,
            PREFIX,
            0
        ) as Handler,
    )
}

/// The `(IncDec, Jump)` back edge whose target is its loop's test alone, `fused_rows` with the test's
/// comparison fixed (`CMP`, `lane_frame::target_comparison`).
pub(super) const fn inc_dec_test_row<const CMP: u8>() -> Handler {
    fused_rows!(
        { quench_runtime::staged::INC_DEC_ROW },
        { quench_runtime::staged::JUMP_ROW },
        false,
        { quench_runtime::staged::FUSED_TARGET },
        { quench_runtime::staged::COMPARE_JUMP_ROW },
        { quench_runtime::staged::NO_LINK },
        CMP
    ) as Handler
}

/// The (checked, proven) handler pairs of the back edge over each fixed comparison (`target_comparison`: odd codes
/// name two registers, even ones a register and a constant).
pub(super) fn proven_step_forms() -> [(Handler, Handler); 12] {
    macro_rules! forms { ($($code:literal),*) => { [$((inc_dec_test_row::<$code>(), inc_dec_test_row::<{ $code | lane_frame::PROVEN_STEP }>())),*] }; }
    forms!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)
}

/// The (checked, proven) pair whose checked form is `handler`.
pub(super) fn checked_step(handler: *const ()) -> Option<(Handler, Handler)> {
    proven_step_forms()
        .into_iter()
        .find(|(checked, _)| *checked as *const () == handler)
}

/// The comparison jumps whose operands the int32 kinds prove (`lane_frame::proven_compare_jump`): each takes its proven
/// instance, which reads its register operands untagged. One that reads a speculative register is listed in
/// `speculating` with its formed instance (`LaneView::retire_int_speculation`), which it takes back once an update
/// overflows that register. A register pair the kinds do not prove takes its guarded instance (`guarded_compare_jump`),
/// which tests the tags once per execution. Runs after fusion, so the fused runs and back edges keep the plain rows they were built on.
pub(super) fn prove_compare_jumps(
    constants: &[Value],
    records: &mut [LaneInstruction],
    kinds: &int_kinds::IntKinds,
    speculating: &mut Vec<(u32, *const (), *const ())>,
) {
    use quench_runtime::bytecode::Operand;
    for (pc, record) in records.iter_mut().enumerate() {
        let proven = |operand: Operand| {
            operand
                .register_index()
                .is_some_and(|register| kinds.proven(pc, register))
        };
        let speculative = |operand: Operand| {
            operand
                .register_index()
                .is_some_and(|register| kinds.of(pc, register) == int_kinds::Kind::Speculative)
        };
        let (left, right) = (Operand(record.b), Operand(record.c));
        let Some((proven_handler, formed)) =
            lane_frame::proven_compare_jump(record, constants, proven)
        else {
            if let Some(guarded) = lane_frame::guarded_compare_jump(record) {
                record.handler = guarded as *const ();
            }
            continue;
        };
        if speculative(left) || speculative(right) {
            speculating.push((pc as u32, proven_handler as *const (), formed as *const ()));
        }
        record.handler = proven_handler as *const ();
    }
}

/// `handler`, a back edge's `FUSED_TARGET` record, with its test's comparison fixed where it is the
/// `(IncDec, Jump)` pair's run of the test `test` alone and that test is one `target_comparison`
/// fixes: the loop's step then switches on no operator. Any other handler is itself.
pub(super) fn fixed_comparison(handler: Handler, test: &LaneInstruction) -> Handler {
    if handler as *const () != inc_dec_test_row::<0>() as *const () {
        return handler;
    }
    match lane_frame::target_comparison(test) {
        code @ FIRST_FIXED_COMPARISON..=LAST_FIXED_COMPARISON => {
            FIXED_COMPARISON_ROWS[usize::from(code - FIRST_FIXED_COMPARISON)]
        }
        _ => handler,
    }
}

/// The `FUSED_TARGET` form of a lone backward jump whose target run is `PREFIX` then `TEST`: the jump's
/// record `row_jump` with that run (`target_run`).
pub(super) fn lone_target_form<const PREFIX: u16, const TEST: u16>() -> TargetForm {
    (
        target_run_holds::<PREFIX, { quench_runtime::staged::NO_LINK }, TEST>
            as fn(*const (), &dyn Fn(usize) -> *const ()) -> bool,
        row_jump!(
            JUMP,
            true,
            FLAG_UNREAD,
            PREFIX,
            { quench_runtime::staged::NO_LINK },
            TEST
        ) as Handler,
    )
}

/// The `FUSED_TARGET` form of a lone backward jump whose target run is `PREFIX`, a copy (`FUSED_TARGET_COPY_ROWS`)
/// and `TEST`: the jump's record `row_jump` with that run, its copy slot the copy (`target_run`).
pub(super) fn lone_copy_target_form<const PREFIX: u16, const TEST: u16>() -> TargetForm {
    (
        target_run_holds::<PREFIX, { quench_runtime::staged::FUSED_TARGET_COPY_ROWS[0] }, TEST>
            as fn(*const (), &dyn Fn(usize) -> *const ()) -> bool,
        row_jump!(
            JUMP,
            true,
            FLAG_UNREAD,
            PREFIX,
            { quench_runtime::staged::FUSED_TARGET_COPY_ROWS[0] },
            TEST
        ) as Handler,
    )
}

/// The `FUSED_TARGET` forms of the pair `(A, B)`'s back edge.
pub(super) fn pair_target_forms<const A: u16, const B: u16>() -> [TargetForm; 12] {
    target_forms!(pair_target_form, A, B)
}

/// The `FUSED_TARGET` forms of a lone backward jump.
pub(super) fn lone_target_forms() -> [TargetForm; 12] {
    target_forms!(lone_target_form)
}

/// The nine `FUSED_TARGET` forms of a lone back jump's copy run: each `FUSED_TARGET_PREFIX_ROWS` row, then
/// the copy, then each `FUSED_TARGET_ROWS` test.
pub(super) fn lone_copy_target_forms() -> [TargetForm; 9] {
    [
        lone_copy_target_form::<
            { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[0] },
            { quench_runtime::staged::FUSED_TARGET_ROWS[0] },
        >(),
        lone_copy_target_form::<
            { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[0] },
            { quench_runtime::staged::FUSED_TARGET_ROWS[1] },
        >(),
        lone_copy_target_form::<
            { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[0] },
            { quench_runtime::staged::FUSED_TARGET_ROWS[LAST_TEST_ROW] },
        >(),
        lone_copy_target_form::<
            { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[1] },
            { quench_runtime::staged::FUSED_TARGET_ROWS[0] },
        >(),
        lone_copy_target_form::<
            { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[1] },
            { quench_runtime::staged::FUSED_TARGET_ROWS[1] },
        >(),
        lone_copy_target_form::<
            { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[1] },
            { quench_runtime::staged::FUSED_TARGET_ROWS[LAST_TEST_ROW] },
        >(),
        lone_copy_target_form::<
            { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[LAST_PREFIX_ROW] },
            { quench_runtime::staged::FUSED_TARGET_ROWS[0] },
        >(),
        lone_copy_target_form::<
            { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[LAST_PREFIX_ROW] },
            { quench_runtime::staged::FUSED_TARGET_ROWS[1] },
        >(),
        lone_copy_target_form::<
            { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[LAST_PREFIX_ROW] },
            { quench_runtime::staged::FUSED_TARGET_ROWS[LAST_TEST_ROW] },
        >(),
    ]
}

/// The handler of the first form of `forms` whose target run holds at `target` (`after` as `target_run_holds`).
pub(super) fn target_run_handler(
    forms: &[TargetForm],
    target: *const (),
    after: &dyn Fn(usize) -> *const (),
) -> Option<Handler> {
    forms
        .iter()
        .find(|(holds, _)| holds(target, after))
        .map(|(_, handler)| *handler)
}

/// The handler of a lone back jump's target run at `target`: the first of `lone` that holds, else, where the
/// record after the target is a copy (`FUSED_TARGET_COPY_ROWS`) whose destination the test after it names
/// (`a`, `b` or `c`), the first of `lone_copy` that holds. The copy's register write is the copy's own row's.
pub(super) fn lone_target_handler(
    lone: &[TargetForm],
    lone_copy: &[TargetForm],
    records: &[LaneInstruction],
    target: usize,
    after: &dyn Fn(usize) -> *const (),
) -> Option<Handler> {
    let target_handler = records.get(target)?.handler;
    if let Some(handler) = target_run_handler(lone, target_handler, after) {
        return Some(handler);
    }
    let copied = match (records.get(target + 1), records.get(target + COPY_RUN_TEST)) {
        (Some(copy), Some(test)) => [test.a, test.b, test.c].contains(&copy.a),
        _ => false,
    };
    if !copied {
        return None;
    }
    target_run_handler(lone_copy, target_handler, after)
}

/// Gives each backward jump whose target run holds (a test, or a variable read or an update then a test,
/// at the jump's target: `FUSED_TARGET_ROWS`, `FUSED_TARGET_PREFIX_ROWS`) the `FUSED_TARGET` record, in
/// one of two places, the target keeping its own row for every other entry:
/// - a jump after one of `BACK_EDGE_PAIRS`' pairs: the pair's record becomes the pair, the jump and the
///   target run in one dispatch (`pair_target_forms`);
/// - a jump with no pair before it: the jump's own record runs the target run (`lone_target_forms`).
/// Runs after `fuse_chains` and before `fuse_rows`, so the target records are still their own rows, and
/// a lone jump is not rewritten where `fuse_rows` would fuse the record before it with the jump.
///
/// Subsumes `lane_inc_dec_loop` and `lane_inc_dec_small_loop` (an update pair into a register or constant
/// test), `lane_inc_dec_load_loop` (an update pair into a loaded bound, then its test), `lane_jump_back_nullish`
/// and `specialize_nullish_back_edges` (a lone back jump into a nullish test), and `lane_jump_back_update_small`
/// (an update then its test, and its copy-then-test form: a lone back jump whose target is an update, a `Move`
/// the test after it reads, then the test; `lone_copy_target_forms`).
pub(crate) fn fuse_target_backedges(records: &mut [LaneInstruction], osr_loop: bool) {
    let pairs = back_edge_pairs();
    let lone = lone_target_forms();
    let lone_copy = lone_copy_target_forms();
    let back = jump_row::<JUMP>(true) as *const ();
    for jump in 0..records.len() {
        if records[jump].handler != back {
            continue;
        }
        let Some(target) = back_edge_target(records, jump) else {
            continue;
        };
        fuse_back_edge(records, jump, target, &pairs, &lone, &lone_copy, osr_loop);
    }
}

/// Fuses the back jump `jump`, which jumps to `target`, with the record before it, a pair's or a lone back edge.
fn fuse_back_edge(
    records: &mut [LaneInstruction],
    jump: usize,
    target: usize,
    pairs: &[(fn(*const ()) -> bool, [TargetForm; 12]); 3],
    lone: &[TargetForm],
    lone_copy: &[TargetForm],
    osr_loop: bool,
) {
    let Some(head) = jump.checked_sub(1) else {
        // No record before the jump: a lone back jump.
        fuse_lone_back_edge(records, jump, target, lone, lone_copy);
        return;
    };
    let first = records[head].handler;
    if let Some((_, forms)) = pairs.iter().find(|(first_row, _)| first_row(first)) {
        fuse_pair_back_edge(records, head, jump, target, forms, osr_loop);
        return;
    }
    // The window pair (`fuse_rows`' `window_pairs`) whose first row is a window local's stores before a jump: leave its jump.
    if lane_frame::is_window_row::<{ quench_runtime::staged::FUSED_ROWS[WINDOW_STORE_PAIR].0 }>(
        first,
    ) {
        return;
    }
    fuse_lone_back_edge(records, jump, target, lone, lone_copy);
}

/// The back edge pairs (`FUSED_ROWS` entries 31, 32 and 37), each with its first row's test and its `FUSED_TARGET` forms.
fn back_edge_pairs() -> [(fn(*const ()) -> bool, [TargetForm; 12]); 3] {
    macro_rules! pair {
        ($pair:literal) => {
            (
                (|handler| plain_row::<{ quench_runtime::staged::FUSED_ROWS[$pair].0 }>(handler))
                    as fn(*const ()) -> bool,
                pair_target_forms::<
                    { quench_runtime::staged::FUSED_ROWS[$pair].0 },
                    { quench_runtime::staged::FUSED_ROWS[$pair].1 },
                >(),
            )
        };
    }
    [pair!(31), pair!(32), pair!(37)]
}

/// The record a backward jump at `jump` jumps to, where its distance names one of `records`. The distance is in bytes
/// from the jump record, as `take_jump` reads it.
fn back_edge_target(records: &[LaneInstruction], jump: usize) -> Option<usize> {
    let record = std::mem::size_of::<LaneInstruction>() as isize;
    usize::try_from(jump as isize + records[jump].jump() / record)
        .ok()
        .filter(|&target| target < records.len())
}

/// Gives the lone back jump `jump`, whose target run holds (`lone_target_handler`), the `FUSED_TARGET` record of that run.
fn fuse_lone_back_edge(
    records: &mut [LaneInstruction],
    jump: usize,
    target: usize,
    lone: &[TargetForm],
    lone_copy: &[TargetForm],
) {
    let handler = {
        let after = |k: usize| {
            records
                .get(target + k)
                .map_or(std::ptr::null(), |record_at| record_at.handler)
        };
        lone_target_handler(lone, lone_copy, records, target, &after)
    };
    if let Some(handler) = handler {
        records[jump].mode = target_test_word(|k| records.get(target + k));
        records[jump].handler = handler as *const ();
    }
}

/// Gives the pair before back edge `jump`, at `head`, the `FUSED_TARGET` record of its target run `forms` holds for
/// (`pair_target_forms`), unless a move at a hot OSR latch keeps its own record, as `fuse_rows` keeps it.
fn fuse_pair_back_edge(
    records: &mut [LaneInstruction],
    head: usize,
    jump: usize,
    target: usize,
    forms: &[TargetForm],
    osr_loop: bool,
) {
    let latch =
        osr_loop && plain_row::<{ quench_runtime::staged::MOVE_ROW }>(records[head].handler);
    if latch {
        return;
    }
    let target_handler = records[target].handler;
    let handler = {
        let after = |k: usize| {
            records
                .get(target + k)
                .map_or(std::ptr::null(), |record_at| record_at.handler)
        };
        target_run_handler(forms, target_handler, &after)
    };
    if let Some(handler) = handler {
        let handler = fixed_comparison(handler, &records[target]);
        let word = target_word(&records[jump]) | target_test_word(|k| records.get(target + k));
        records[head].handler = handler as *const ();
        records[head].mode = word;
    }
}

/// The target test code of a back edge's record `mode` (`lane_frame::TARGET_TEST_SHIFT`): the code of the run's first record (`run(k)`) past its prefix and copy rows where that is a plain comparison jump.
pub(super) fn target_test_word<'a>(run: impl Fn(usize) -> Option<&'a LaneInstruction>) -> u64 {
    use quench_runtime::staged::{
        COMPARE_JUMP_ROW as TEST, FUSED_TARGET_COPY_ROWS as C, FUSED_TARGET_PREFIX_ROWS as P,
    };
    let passes = |h| {
        plain_row::<{ P[0] }>(h)
            || plain_row::<{ P[1] }>(h)
            || plain_row::<{ P[LAST_PREFIX_ROW] }>(h)
            || plain_row::<{ C[0] }>(h)
    };
    let test = (0..TEST_RUN_RECORDS)
        .map_while(&run)
        .find(|record| !passes(record.handler))
        .filter(|record| plain_row::<TEST>(record.handler));
    test.map_or(0, |record| {
        u64::from(lane_frame::target_comparison(record)) << lane_frame::TARGET_TEST_SHIFT
    })
}

/// The handler of the `IncDec` record `update` that the record `jump` follows, where `jump` is an
/// unconditional jump: the generated pair of `IncDec` and `Jump` (`fused_row`, the `staged::FUSED_ROWS`
/// entry of that pair, `FUSED_PLAIN`). `None` for any other pair. A backward jump whose target run holds
/// at `target` (a test, or a variable read or an update then a test) takes the pair's `FUSED_TARGET`
/// record instead (`pair_target_forms`), so the target run runs in the same dispatch. The loader's
/// `fuse_rows` pass and a loop site that retires (`loop_retire_in_lane`) fuse by it, so a declined loop runs
/// what the interpreter's own does. The target record keeps its own row.
///
/// Returns the handler and the record's `mode` word (`target_word`), which the caller writes with it.
pub(super) fn update_fusion(
    update: &LaneInstruction,
    jump: &LaneInstruction,
    target: Option<Ip>,
) -> Option<(Handler, u64)> {
    update_direction(update)?;
    let backward = match jump.handler {
        plain if plain == jump_row::<JUMP>(true) as *const () => true,
        plain if plain == jump_row::<JUMP>(false) as *const () => false,
        _ => return None,
    };
    if let (true, Some(target)) = (backward, target) {
        let forms = pair_target_forms::<
            { quench_runtime::staged::INC_DEC_ROW },
            { quench_runtime::staged::JUMP_ROW },
        >();
        // SAFETY: a backward jump's target is a validated record of the running view.
        let target_handler = unsafe { (*target).handler };
        // A target run's rows fall through to the records after it, which validation makes records of the view
        // (a copy is a value row, so the record after it is one too).
        let after = |k: usize| unsafe { (*(0..k).fold(target, |at, _| following(at))).handler };
        if let Some(handler) = target_run_handler(&forms, target_handler, &after) {
            // SAFETY: as the read of `target_handler`.
            let handler = fixed_comparison(handler, unsafe { &*target });
            // SAFETY: as `after`: the run's rows fall through to records of the view.
            let test =
                target_test_word(|k| Some(unsafe { &*(0..k).fold(target, |at, _| following(at)) }));
            return Some((handler, target_word(jump) | test));
        }
    }
    let pair = lane_frame::fused_row::<
        { quench_runtime::staged::INC_DEC_ROW },
        { quench_runtime::staged::JUMP_ROW },
        { quench_runtime::staged::FUSED_PLAIN },
    >(backward);
    Some((pair, target_word(jump)))
}

/// The `mode` word of a `FUSED_ROWS` or `FUSED_TARGET` pair record whose second row is the jump `jump`:
/// its direction (`MODE_BACKWARD` where the jump's distance is not positive, as `fused_rows` reads it).
pub(super) fn target_word(jump: &LaneInstruction) -> u64 {
    if jump.jump() <= 0 {
        quench_runtime::staged::MODE_BACKWARD
    } else {
        0
    }
}

/// Whether `record`, an `IncDec` running its row (`generated_row`), decrements (its immediate flag);
/// `None` for any other record.
pub(super) fn update_direction(record: &LaneInstruction) -> Option<bool> {
    is_row::<{ quench_runtime::staged::INC_DEC_ROW }>(record.handler).then(|| record.imm() != 0)
}
