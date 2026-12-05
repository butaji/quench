//! The b-jit's regexp programs: each instruction becomes the stencil row of its shape
//! (`quench-bjit/stencils/regexp_rows.rs`, `quench_regexp`'s own row run on the stencil
//! projection), copied and patched behind the entry routine with the u-jit's `NativeFn` ABI,
//! so a stitched search is placed and called where a compiled one is. What an instruction
//! names in the program's tables (sets, lists, guards, dispatch intervals, the rows of each pc
//! and resume) the rows read through the program record (`RegexpProgram`), which lives beside
//! the code.

use crate::compiled::stitcher::{self, Behind};
use crate::compiled::wasm_stitch::{FRAME_ALIGN, RETURN_ADDRESS_BYTES};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_bjit::regexp::{self as codes, RegexpProgram};
use quench_bjit::{HOLES, Row, Stencil, padded_holes};
use quench_regexp::backtrack::native::{
    NATIVE_FRAME_WORDS, NativeCode, NativeFn, NativePlan, NativeRestarts,
};
use quench_regexp::backtrack::Inst;

#[path = "stitch/resume_rows.rs"]
mod resume_rows;
#[path = "stitch/rows.rs"]
mod rows;

use resume_rows::resumes;
use rows::{
    Planned, Target, admission_words, backtrack_row, enter_row, instruction, leaf,
    restart_entry_row, test_word,
};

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

/// Whether this target's library has the regexp rows (x86-64 builds them; `regexp_entry.rs`).
pub(crate) fn available() -> bool {
    stitcher::routine("entry_regexp").is_ok()
}

/// The program's stitched search, or `None` where a row or routine is not in the library
/// (a target without the regexp rows).
pub(crate) fn stitch(plan: &NativePlan) -> Option<Stitched> {
    let count = plan.insts.len();
    let looks = lookahead_pcs(plan);
    let (restart_mode, restart) = restart_words(plan);
    let rows = row_plan(plan, &looks, restart_mode, count);
    let mut tables = new_tables(plan, count);
    fill_dispatches(plan, &mut tables);
    let program = program_record(plan, count, &tables, restart);
    let holes = row_holes(&rows, &program);
    let stencils: Vec<Stencil> = rows
        .planned
        .iter()
        .map(|row| stitcher::library(&row.name))
        .collect::<Option<_>>()?;
    let (code, offsets) = place_rows(&rows, &stencils, &holes, &looks)?;
    Some(Stitched {
        code,
        program,
        tables,
        pc_offsets: (0..count).map(|pc| offsets[1 + pc]).collect(),
        resume_offsets: resume_offsets(&rows, &offsets, count),
        leaves: leaf_offsets(plan, &rows, &offsets),
    })
}

/// The pcs of the program's lookaheads, in order.
fn lookahead_pcs(plan: &NativePlan) -> Vec<u32> {
    plan.insts
        .iter()
        .enumerate()
        .filter_map(|(pc, inst)| matches!(inst, Inst::Look { .. }).then_some(pc as u32))
        .collect()
}

/// The restart mode of `plan`'s search, and the admission words its restart row carries.
fn restart_words(plan: &NativePlan) -> (u8, [u64; ROW_HOLE_COUNT]) {
    match plan.restarts {
        NativeRestarts::Caller => (codes::RESTART_CALLER, [0; ROW_HOLE_COUNT]),
        NativeRestarts::Every => (codes::RESTART_EVERY, [0; ROW_HOLE_COUNT]),
        NativeRestarts::Admitted(admission) => {
            (codes::RESTART_ADMITTED, admission_words(admission))
        }
    }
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
    let mut planned = vec![enter_row(plan)];
    planned.extend((0..count as u32).map(|pc| instruction(plan, looks, pc)));
    let backtrack = planned.len();
    planned.push(backtrack_row());
    let restart_row = planned.len();
    planned.push(restart_entry_row(plan, restart_mode));
    let resume_rows = resumes(plan);
    let first_resume = planned.len();
    let ids = resume_ids(&resume_rows, count);
    planned.extend(resume_rows.into_iter().map(|(_, _, row)| row));
    let fail = planned.len();
    planned.push(leaf("leave_regexp_fail"));
    let overflow = planned.len();
    planned.push(leaf("leave_regexp_overflow"));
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

/// Each resume row's id: its kind over the pcs, which indexes the program's resume table.
fn resume_ids(resume_rows: &[(u8, u32, Planned)], count: usize) -> Vec<usize> {
    resume_rows
        .iter()
        .map(|(kind, pc, _)| usize::from(*kind) * count + *pc as usize)
        .collect()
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

/// Each row's holes: the program record's address, the row's pc, and its first two operands
/// and third.
fn row_holes(rows: &RowPlan, program: &RegexpProgram) -> Vec<[u64; HOLES]> {
    let address = program as *const RegexpProgram as u64;
    rows.planned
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
        .collect()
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

/// Each resume's code offset by its id (`resume_ids`), None where no instruction pushes it.
fn resume_offsets(rows: &RowPlan, offsets: &[usize], count: usize) -> Vec<Option<usize>> {
    let mut slots = vec![None; codes::RESUME_KINDS * count];
    for (index, id) in rows.ids.iter().enumerate() {
        slots[*id] = Some(offsets[rows.first_resume + index]);
    }
    slots
}

/// The accept, fail and overflow leaves' code offsets: accept is the match row when the program
/// has one, else the fail row.
fn leaf_offsets(plan: &NativePlan, rows: &RowPlan, offsets: &[usize]) -> [usize; 3] {
    let match_row = (0..plan.insts.len())
        .find(|pc| matches!(plan.insts[*pc], Inst::Match))
        .map(|pc| 1 + pc);
    [
        match_row.map_or(offsets[rows.fail], |row| offsets[row]),
        offsets[rows.fail],
        offsets[rows.overflow],
    ]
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
