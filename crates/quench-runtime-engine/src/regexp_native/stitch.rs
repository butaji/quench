//! The b-jit's regexp programs: each instruction becomes the stencil row of its shape
//! (`quench-bjit/stencils/regexp_rows.rs`, `quench_regexp`'s own row run on the stencil
//! projection), copied and patched behind the entry routine with the u-jit's `NativeFn` ABI,
//! so a stitched search is placed and called where a compiled one is. What an instruction
//! names in the program's tables (sets, lists, guards, dispatch intervals, the rows of each pc
//! and resume) the rows read through the program record (`RegexpProgram`), which lives beside
//! the code.

use crate::compiled::stitcher::{self, Behind};
use crate::compiled::wasm_stitch::{FRAME_ALIGN, HIGH_HALF_SHIFT, RETURN_ADDRESS_BYTES};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_bjit::regexp::{self as codes, RegexpCode, RegexpProgram};
use quench_bjit::{HOLES, Row, Stencil, padded_holes};
use quench_regexp::backtrack::matcher::Admission;
use quench_regexp::backtrack::native::{
    NATIVE_FRAME_WORDS, NativeCode, NativeFn, NativePlan, NativeRestarts,
};
use quench_regexp::backtrack::{Assertion, Inst, UnitTest};

/// The tables the program record points into, kept with the code.
struct Tables {
    pcs: Box<[usize]>,
    resumes: Box<[usize]>,
    sets: Box<[[u8; 256]]>,
    lists: Box<[u32]>,
    guards: Box<[[u64; 3]]>,
    intervals: Box<[[u32; 4]]>,
    dispatch_starts: Box<[u32]>,
    followers: Box<[u64]>,
}

/// A stitched search: its code, and the record and tables its rows read.
pub(crate) struct Stitched {
    code: Vec<u8>,
    program: Box<RegexpProgram>,
    tables: Tables,
    /// The code offsets of each pc's row, each resume's row (by id past `FIRST_RESUME`), and
    /// the accept, fail and overflow leaves, which the record holds as addresses once placed.
    pc_offsets: Vec<usize>,
    resume_offsets: Vec<Option<usize>>,
    leaves: [usize; 3],
}

const _: () = assert!(
    codes::FRAME_WORDS == NATIVE_FRAME_WORDS,
    "the stencil frame is the u-jit's"
);

/// The codes of the assertions a row tests, by their `Assertion`.
const START_BUFFER_CODE: u8 = 2;
const END_BUFFER_CODE: u8 = 3;
const END_BUFFER_OPTIONAL_NEWLINE_CODE: u8 = 4;
const BOUNDARY_CODE: u8 = 5;
const NON_BOUNDARY_CODE: u8 = 6;
/// The shape of an atomic repeat.
const ATOMIC_REPEAT_SHAPE: u8 = 3;
/// The holes a row carries: its three operands.
const ROW_HOLE_COUNT: usize = 3;
/// The bytes a lookahead's mark takes in the context.
const MARK_BYTES: usize = 8;
/// The first code past the ASCII range, and the last code within it.
const ASCII_LIMIT: u32 = 128;
const ASCII_LAST: u32 = 127;
/// The leaf an overflowing search leaves through, among the three leaves.
const OVERFLOW_LEAF: usize = 2;
/// The third hole of a row.
const THIRD_HOLE: usize = 2;

fn test_word(test: UnitTest) -> u64 {
    match test {
        UnitTest::Exact(unit) => u64::from(unit),
        UnitTest::Set(set) => codes::TEST_SET | u64::from(set),
    }
}

/// A test's kind and its hole.
fn test_code(test: UnitTest) -> (u8, u64) {
    match test {
        UnitTest::Exact(unit) => (codes::EXACT, u64::from(unit)),
        UnitTest::Set(set) => (codes::SET, u64::from(set)),
    }
}

fn admission_words(admission: Admission<UnitTest>) -> [u64; 3] {
    [
        u64::from(admission.at_start),
        u64::from(admission.at_end),
        test_word(admission.units),
    ]
}

fn assertion_code(assertion: Assertion) -> u8 {
    match assertion {
        Assertion::Start => 0,
        Assertion::End => 1,
        Assertion::StartBuffer => START_BUFFER_CODE,
        Assertion::EndBuffer => END_BUFFER_CODE,
        Assertion::EndBufferOptionalNewline => END_BUFFER_OPTIONAL_NEWLINE_CODE,
        Assertion::Boundary => BOUNDARY_CODE,
        Assertion::NonBoundary => NON_BOUNDARY_CODE,
    }
}

/// Whether this target's library has the regexp rows (x86-64 builds them; `regexp_entry.rs`).
pub(crate) fn available() -> bool {
    stitcher::routine("entry_regexp").is_ok()
}

/// One placed row: a library row by its codes or a routine, its operand holes (2 to 4) and the
/// pc its taken successor is.
struct Planned {
    name: String,
    holes: [u64; 3],
    pc: u32,
    taken: Option<Target>,
}

#[derive(Clone, Copy)]
enum Target {
    Pc(u32),
    Backtrack,
    Restart,
}

fn row(
    (kind, first, second): RegexpCode,
    pc: u32,
    holes: [u64; 3],
    taken: Option<Target>,
) -> Planned {
    Planned {
        name: codes::regexp_name((kind, first, second)),
        holes,
        pc,
        taken,
    }
}

/// The row of the instruction at `pc`: its shape's codes and operands, and the pc it takes.
fn instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    match plan.insts[pc as usize] {
        Inst::Unit(test) => {
            let (kind, value) = test_code(test);
            row((codes::UNIT, kind, 0), pc, [value, 0, 0], None)
        }
        Inst::UnitBack(test) => {
            let (kind, value) = test_code(test);
            row((codes::UNIT_BACK, kind, 0), pc, [value, 0, 0], None)
        }
        Inst::UnitRepeat {
            test,
            min,
            max,
            greedy,
            atomic,
        } => {
            let (kind, value) = test_code(test);
            let shape = if !greedy {
                0
            } else if atomic {
                ATOMIC_REPEAT_SHAPE
            } else {
                1
            };
            row(
                (codes::UNIT_REPEAT, kind, shape),
                pc,
                [value, u64::from(min), u64::from(max)],
                None,
            )
        }
        Inst::UnitRepeatBack {
            test,
            min,
            max,
            greedy,
        } => {
            let (kind, value) = test_code(test);
            row(
                (codes::UNIT_REPEAT_BACK, kind, u8::from(greedy)),
                pc,
                [value, u64::from(min), u64::from(max)],
                None,
            )
        }
        Inst::Assert(test) => row(
            (
                codes::ASSERT,
                assertion_code(test.assertion),
                u8::from(test.multiline) | u8::from(test.word_ignore_case) << 1,
            ),
            pc,
            [0; ROW_HOLE_COUNT],
            None,
        ),
        Inst::Match => Planned {
            name: "leave_regexp_match".to_string(),
            holes: [0; ROW_HOLE_COUNT],
            pc,
            taken: None,
        },
        _ => flow_instruction(plan, looks, pc),
    }
}

/// The row of a branch, loop or jump instruction at `pc` (`instruction`).
fn flow_instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    let taken = |target: u32| Some(Target::Pc(target));
    match plan.insts[pc as usize] {
        Inst::Split { alternative } => row(
            (codes::SPLIT, 0, 0),
            pc,
            [u64::from(alternative), 0, 0],
            None,
        ),
        Inst::GuardedSplit { alternative, guard } => row(
            (codes::GUARDED_SPLIT, 0, 0),
            pc,
            [u64::from(alternative), u64::from(guard), 0],
            taken(alternative),
        ),
        Inst::Dispatch { table } => {
            row((codes::DISPATCH, 0, 0), pc, [u64::from(table), 0, 0], None)
        }
        Inst::Jump(target) => row((codes::JUMP, 0, 0), pc, [0; ROW_HOLE_COUNT], taken(target)),
        Inst::LoopInit { counter } => row(
            (codes::LOOP_INIT, 0, 0),
            pc,
            [u64::from(counter), 0, 0],
            None,
        ),
        Inst::LoopHead {
            counter,
            min,
            max,
            greedy,
            exit,
        } => row(
            (codes::LOOP_HEAD, u8::from(greedy), 0),
            pc,
            [
                u64::from(counter),
                u64::from(min) << HIGH_HALF_SHIFT | u64::from(max),
                u64::from(exit),
            ],
            taken(exit),
        ),
        Inst::LoopIterate { start } => row(
            (codes::LOOP_ITERATE, 0, 0),
            pc,
            [u64::from(start), 0, 0],
            None,
        ),
        Inst::EmptyCheck { start } => row(
            (codes::EMPTY_CHECK, 0, 0),
            pc,
            [u64::from(start), 0, 0],
            None,
        ),
        Inst::LoopTail {
            counter,
            start,
            min,
            head,
        } => row(
            (codes::LOOP_TAIL, 0, 0),
            pc,
            [
                u64::from(counter) << HIGH_HALF_SHIFT | u64::from(start),
                u64::from(min),
                u64::from(head),
            ],
            taken(head),
        ),
        _ => capture_instruction(plan, looks, pc),
    }
}

/// The row of a capture, backreference, class or lookahead instruction at `pc` (`instruction`).
fn capture_instruction(plan: &NativePlan, looks: &[u32], pc: u32) -> Planned {
    let slot = |look: u32| {
        looks
            .iter()
            .position(|known| *known == look)
            .expect("a listed lookahead") as u64
            * MARK_BYTES as u64
    };
    let taken = |target: u32| Some(Target::Pc(target));
    match plan.insts[pc as usize] {
        Inst::CaptureOpen {
            temporary,
            count,
            restores,
        } => row(
            (codes::CAPTURE_OPEN, u8::from(restores), 0),
            pc,
            [u64::from(temporary), u64::from(count), 0],
            None,
        ),
        Inst::CaptureClose { capture, temporary } => row(
            (codes::CAPTURE_CLOSE, 0, 0),
            pc,
            [u64::from(capture), u64::from(temporary), 0],
            None,
        ),
        Inst::CaptureCloseBack { capture, temporary } => row(
            (codes::CAPTURE_CLOSE_BACK, 0, 0),
            pc,
            [u64::from(capture), u64::from(temporary), 0],
            None,
        ),
        Inst::ResetCaptures { first, count } => row(
            (codes::RESET_CAPTURES, 0, 0),
            pc,
            [u64::from(first), u64::from(count), 0],
            None,
        ),
        Inst::Backreference {
            first,
            count,
            ignore_case,
            unicode,
        } => row(
            (
                codes::BACKREFERENCE,
                u8::from(ignore_case) | u8::from(unicode) << 1,
                0,
            ),
            pc,
            [u64::from(first), u64::from(count), 0],
            None,
        ),
        Inst::BackreferenceBack {
            first,
            count,
            ignore_case,
            unicode,
        } => row(
            (
                codes::BACKREFERENCE,
                u8::from(ignore_case) | u8::from(unicode) << 1,
                1,
            ),
            pc,
            [u64::from(first), u64::from(count), 0],
            None,
        ),
        Inst::ClassWidths { class, backward } => row(
            (codes::CLASS_WIDTHS, u8::from(backward), 0),
            pc,
            [u64::from(class), 0, 0],
            None,
        ),
        Inst::Look { negative, end } => row(
            (codes::LOOK, u8::from(negative), 0),
            pc,
            [u64::from(end), slot(pc), 0],
            None,
        ),
        Inst::LookSucceed => {
            let (look, negative, end) = look_of(plan, pc);
            row(
                (codes::LOOK_SUCCEED, u8::from(negative), 0),
                pc,
                [u64::from(end), slot(look), 0],
                taken(end),
            )
        }
        _ => unreachable!("every instruction is a unit, a flow or a capture instruction"),
    }
}

/// The lookahead whose body ends at the `LookSucceed` at `pc`: its pc, negativity and end.
fn look_of(plan: &NativePlan, pc: u32) -> (u32, bool, u32) {
    plan.insts
        .iter()
        .enumerate()
        .find_map(|(look, inst)| match inst {
            Inst::Look { negative, end } if *end == pc + 1 => Some((look as u32, *negative, *end)),
            _ => None,
        })
        .expect("a LookSucceed ends a lookahead's body")
}

/// The resumes the program's instructions push, each with its row: a choice at every pc (a
/// split's alternative, a dispatch's branch, a loop's other way, a class's shorter match), a
/// repeat's give-back or take-more after it, a lookahead's failure.
fn resumes(plan: &NativePlan) -> Vec<(u8, u32, Planned)> {
    let mut rows = Vec::new();
    let resume = |kind: u8, second: u8, pc: u32, holes: [u64; 3], taken: u32| {
        row(
            (codes::RESUME, kind, second),
            pc,
            holes,
            Some(Target::Pc(taken)),
        )
    };
    for pc in 0..plan.insts.len() as u32 {
        rows.push((
            codes::RESUME_CHOICE,
            pc,
            resume(codes::RESUME_CHOICE, 0, pc, [0; ROW_HOLE_COUNT], pc),
        ));
    }
    for (repeat, inst) in plan.insts.iter().enumerate() {
        let after = repeat as u32 + 1;
        match *inst {
            Inst::UnitRepeat {
                greedy: true,
                atomic: false,
                ..
            } => rows.push((
                codes::RESUME_GREEDY,
                after,
                resume(codes::RESUME_GREEDY, 0, after, [0; ROW_HOLE_COUNT], after),
            )),
            Inst::UnitRepeat {
                test,
                greedy: false,
                ..
            } => {
                let (kind, value) = test_code(test);
                rows.push((
                    codes::RESUME_LAZY,
                    after,
                    resume(codes::RESUME_LAZY, kind, after, [value, 0, 0], after),
                ));
            }
            Inst::UnitRepeatBack { greedy: true, .. } => rows.push((
                codes::RESUME_GREEDY_BACK,
                after,
                resume(
                    codes::RESUME_GREEDY_BACK,
                    0,
                    after,
                    [0; ROW_HOLE_COUNT],
                    after,
                ),
            )),
            Inst::UnitRepeatBack {
                test,
                greedy: false,
                ..
            } => {
                let (kind, value) = test_code(test);
                rows.push((
                    codes::RESUME_LAZY_BACK,
                    after,
                    resume(codes::RESUME_LAZY_BACK, kind, after, [value, 0, 0], after),
                ));
            }
            Inst::Look { negative, end } => {
                let look = repeat as u32;
                rows.push((
                    codes::RESUME_LOOK_FAIL,
                    look,
                    resume(
                        codes::RESUME_LOOK_FAIL,
                        u8::from(negative),
                        look,
                        [u64::from(end), 0, 0],
                        end,
                    ),
                ));
            }
            _ => {}
        }
    }
    rows
}

/// The context's bytes past the six saved registers: its words and the lookaheads' marks, 8
/// more than a multiple of 16 so the call of the first row is aligned (`regexp_entry.rs`).
fn frame_bytes(looks: usize) -> u64 {
    let bytes = (codes::CONTEXT_MARKS + MARK_BYTES * looks) as u64;
    if bytes % FRAME_ALIGN == RETURN_ADDRESS_BYTES {
        bytes
    } else {
        bytes + RETURN_ADDRESS_BYTES
    }
}

/// The program's stitched search, or `None` where a row or routine is not in the library
/// (a target without the regexp rows).
pub(crate) fn stitch(plan: &NativePlan) -> Option<Stitched> {
    let count = plan.insts.len();
    let looks: Vec<u32> = plan
        .insts
        .iter()
        .enumerate()
        .filter_map(|(pc, inst)| matches!(inst, Inst::Look { .. }).then_some(pc as u32))
        .collect();
    let (restart_mode, restart) = match plan.restarts {
        NativeRestarts::Caller => (codes::RESTART_CALLER, [0; ROW_HOLE_COUNT]),
        NativeRestarts::Every => (codes::RESTART_EVERY, [0; ROW_HOLE_COUNT]),
        NativeRestarts::Admitted(admission) => {
            (codes::RESTART_ADMITTED, admission_words(admission))
        }
    };
    let rows = row_plan(plan, &looks, restart_mode, count);
    let mut tables = new_tables(plan, count);
    fill_dispatches(plan, &mut tables);
    let program = program_record(plan, count, &tables, restart);
    let address = &*program as *const RegexpProgram as u64;
    let holes: Vec<[u64; HOLES]> = rows
        .planned
        .iter()
        .map(|row| {
            padded_holes([
                address,
                u64::from(row.pc),
                row.holes[0],
                row.holes[1],
                row.holes[THIRD_HOLE],
            ])
        })
        .collect();
    let stencils: Vec<Stencil> = rows
        .planned
        .iter()
        .map(|row| stitcher::library(&row.name))
        .collect::<Option<_>>()?;
    let (code, offsets) = place_rows(&rows, &stencils, &holes, &looks)?;
    let at = |row: usize| offsets[row];
    let mut resume_offsets = vec![None; codes::RESUME_KINDS * count];
    for (index, id) in rows.ids.iter().enumerate() {
        resume_offsets[*id] = Some(at(rows.first_resume + index));
    }
    let match_row = (0..count)
        .find(|pc| matches!(plan.insts[*pc], Inst::Match))
        .map(|pc| 1 + pc);
    Some(Stitched {
        code,
        program,
        tables,
        pc_offsets: (0..count).map(|pc| at(1 + pc)).collect(),
        resume_offsets,
        leaves: [
            match_row.map_or(at(rows.fail), at),
            at(rows.fail),
            at(rows.overflow),
        ],
    })
}

/// The rows of a search, in the order `stitch` places them, and where each kind sits.
struct RowPlan {
    planned: Vec<Planned>,
    backtrack: usize,
    restart_row: usize,
    first_resume: usize,
    ids: Vec<usize>,
    fail: usize,
    overflow: usize,
}

/// The rows of `plan`, in placement order (`RowPlan`).
fn row_plan(plan: &NativePlan, looks: &[u32], restart_mode: u8, count: usize) -> RowPlan {
    // Rows: the enter row, each pc's row in order (so a pc's next row is the next pc's), the
    // backtrack and restart rows, each resume's row, then the fail and overflow leaves.
    // backtrack and restart rows, each resume's row, then the fail and overflow leaves.
    let mut planned = vec![row(
        (codes::ENTER, 0, 0),
        0,
        [0; ROW_HOLE_COUNT],
        Some(Target::Pc(plan.entry)),
    )];
    planned.extend((0..count as u32).map(|pc| instruction(plan, looks, pc)));
    let backtrack = planned.len();
    planned.push(row(
        (codes::BACKTRACK, 0, 0),
        0,
        [0; ROW_HOLE_COUNT],
        Some(Target::Restart),
    ));
    let restart_row = planned.len();
    planned.push(row(
        (
            codes::RESTART,
            restart_mode,
            u8::from(plan.restart_skip.is_some()),
        ),
        0,
        [0; ROW_HOLE_COUNT],
        Some(Target::Pc(plan.entry)),
    ));
    let resume_rows = resumes(plan);
    let first_resume = planned.len();
    let ids: Vec<usize> = resume_rows
        .iter()
        .map(|(kind, pc, _)| usize::from(*kind) * count + *pc as usize)
        .collect();
    planned.extend(resume_rows.into_iter().map(|(_, _, row)| row));
    let fail = planned.len();
    planned.push(Planned {
        name: "leave_regexp_fail".to_string(),
        holes: [0; ROW_HOLE_COUNT],
        pc: 0,
        taken: None,
    });
    let overflow = planned.len();
    planned.push(Planned {
        name: "leave_regexp_overflow".to_string(),
        holes: [0; ROW_HOLE_COUNT],
        pc: 0,
        taken: None,
    });

    RowPlan {
        planned,
        backtrack,
        restart_row,
        first_resume,
        ids,
        fail,
        overflow,
    }
}

/// The tables of `plan`'s program, its dispatch intervals still empty (`fill_dispatches`).
fn new_tables(plan: &NativePlan, count: usize) -> Tables {
    Tables {
        pcs: vec![0; count].into_boxed_slice(),
        resumes: vec![0; codes::RESUME_KINDS * count].into_boxed_slice(),
        sets: plan.masks.iter().map(set_table).collect(),
        lists: plan.lists.clone(),
        guards: plan
            .guards
            .iter()
            .map(|guard| admission_words(*guard))
            .collect(),
        intervals: Box::default(),
        dispatch_starts: Box::default(),
        followers: (0..=count)
            .map(|pc| match plan.insts.get(pc) {
                Some(Inst::Unit(test)) => test_word(*test),
                _ => codes::NO_TEST,
            })
            .collect(),
    }
}

/// Fills `tables`' dispatch intervals and their starts from `plan`'s dispatch tables.
fn fill_dispatches(plan: &NativePlan, tables: &mut Tables) {
    let mut intervals = Vec::new();
    let mut starts = vec![0u32];
    for table in plan.dispatches.iter() {
        // An ASCII subject reaches only an interval's ASCII part.
        intervals.extend(
            table
                .iter()
                .filter(|interval| interval.lo < ASCII_LIMIT)
                .map(|interval| {
                    [
                        interval.lo,
                        interval.hi.min(ASCII_LAST),
                        interval.first,
                        interval.count,
                    ]
                }),
        );
        starts.push(intervals.len() as u32);
    }
    tables.intervals = intervals.into_boxed_slice();
    tables.dispatch_starts = starts.into_boxed_slice();
}

/// The program record the stitched code reads, over `tables`' arrays.
fn program_record(
    plan: &NativePlan,
    count: usize,
    tables: &Tables,
    restart: [u64; ROW_HOLE_COUNT],
) -> Box<RegexpProgram> {
    Box::new(RegexpProgram {
        pcs: tables.pcs.as_ptr(),
        resumes: tables.resumes.as_ptr(),
        sets: tables.sets.as_ptr(),
        lists: tables.lists.as_ptr(),
        guards: tables.guards.as_ptr(),
        intervals: tables.intervals.as_ptr(),
        dispatch_starts: tables.dispatch_starts.as_ptr(),
        followers: tables.followers.as_ptr(),
        folds: plan.folds,
        classes: plan.classes,
        class_ends: quench_regexp::backtrack::native::native_class_ends as *const () as usize,
        unset: plan.unset,
        insts: count,
        entry: plan.entry as usize,
        accept: 0,
        fail: 0,
        overflow: 0,
        restart,
        restart_skip: plan.restart_skip.map_or(codes::NO_TEST, test_word),
    })
}

/// The stitched code of `rows` behind the entry routine, and the offset of each row in it.
fn place_rows(
    rows: &RowPlan,
    stencils: &[Stencil],
    holes: &[[u64; HOLES]],
    looks: &[u32],
) -> Option<(Vec<u8>, Vec<usize>)> {
    let index_of = |target: Target| match target {
        Target::Pc(pc) => 1 + pc as usize,
        Target::Backtrack => rows.backtrack,
        Target::Restart => rows.restart_row,
    };
    let placed: Vec<Row> = rows
        .planned
        .iter()
        .zip(stencils)
        .zip(holes)
        .map(|((planned, stencil), hole)| Row {
            stencil,
            hole,
            taken: planned.taken.map(index_of),
            cold: false,
        })
        .collect();

    let entry = stitcher::routine("entry_regexp").ok()?;
    // Every row's exit 0 (a failed step) is the backtrack row.
    let (code, _, offsets) = stitcher::stitch_behind(
        (entry, &padded_holes([frame_bytes(looks.len())])),
        &[],
        &placed,
        Behind::Row(rows.backtrack),
    )
    .ok()?;
    Some((code, offsets))
}

impl Stitched {
    /// The search in executable memory: the record's code addresses filled in from where the
    /// code was placed.
    pub(crate) fn publish(self) -> Option<NativeCode> {
        let Self {
            code,
            mut program,
            mut tables,
            pc_offsets,
            resume_offsets,
            leaves,
        } = self;
        let memory = crate::compiled::CodeMemory::new(&code)?;
        let base = memory.pointer() as usize;
        for (slot, offset) in tables.pcs.iter_mut().zip(&pc_offsets) {
            *slot = base + offset;
        }
        // A resume no instruction pushes leaves through the overflow routine, which hands the
        // search to the interpreter.
        for (slot, offset) in tables.resumes.iter_mut().zip(&resume_offsets) {
            *slot = base + offset.unwrap_or(leaves[OVERFLOW_LEAF]);
        }
        program.accept = base + leaves[0];
        program.fail = base + leaves[1];
        program.overflow = base + leaves[OVERFLOW_LEAF];
        // SAFETY: the code begins with the entry routine, of `NativeFn`'s signature.
        let entry = unsafe { std::mem::transmute::<*mut u8, NativeFn>(memory.pointer()) };
        Some(NativeCode {
            entry,
            keep: Box::new((memory, program, tables)),
        })
    }
}

/// A set's table: a byte per byte unit, nonzero for an ASCII unit its mask has, so a run's scan
/// tests a unit with one load.
fn set_table(&[low, high]: &[u64; 2]) -> [u8; 256] {
    const ASCII: usize = 128;
    const WORD_BITS: usize = 64;
    std::array::from_fn(|unit| {
        u8::from(
            unit < ASCII
                && (if unit < WORD_BITS { low } else { high }) >> (unit % WORD_BITS) & 1 != 0,
        )
    })
}
