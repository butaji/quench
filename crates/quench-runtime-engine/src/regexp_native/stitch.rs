//! The b-jit's regexp programs: each instruction becomes the stencil row of its shape
//! (`quench-bjit/stencils/regexp_rows.rs`, `quench_regexp`'s own row run on the stencil
//! projection), copied and patched behind the entry routine with the u-jit's `NativeFn` ABI,
//! so a stitched search is placed and called where a compiled one is. What an instruction
//! names in the program's tables (sets, lists, guards, dispatch intervals, the rows of each pc
//! and resume) the rows read through the program record (`RegexpProgram`), which lives beside
//! the code.

mod rows;

use crate::compiled::stitcher::{self, Behind};
use crate::compiled::wasm_stitch::{FRAME_ALIGN, RETURN_ADDRESS_BYTES};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_bjit::regexp::{self as codes, RegexpProgram};
use quench_bjit::{HOLES, Row, Stencil, padded_holes};
use quench_regexp::backtrack::matcher::Admission;
use quench_regexp::backtrack::native::{
    NATIVE_FRAME_WORDS, NativeCode, NativeFn, NativePlan, NativeRestarts,
};
use quench_regexp::backtrack::{Assertion, Inst, UnitTest};
use rows::{RowPlan, Target, row_plan};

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

/// The bytes a lookahead's mark takes in the context.
const MARK_BYTES: usize = 8;
/// The holes a row carries: its three operands.
const ROW_HOLE_COUNT: usize = 3;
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

fn admission_words(admission: Admission<UnitTest>) -> [u64; 3] {
    [
        u64::from(admission.at_start),
        u64::from(admission.at_end),
        test_word(admission.units),
    ]
}

/// A test's kind and its hole.
pub(super) fn test_code(test: UnitTest) -> (u8, u64) {
    match test {
        UnitTest::Exact(unit) => (codes::EXACT, u64::from(unit)),
        UnitTest::Set(set) => (codes::SET, u64::from(set)),
    }
}

/// The codes of the assertions a row tests, by their `Assertion`.
const START_BUFFER_CODE: u8 = 2;
const END_BUFFER_CODE: u8 = 3;
const END_BUFFER_OPTIONAL_NEWLINE_CODE: u8 = 4;
const BOUNDARY_CODE: u8 = 5;
const NON_BOUNDARY_CODE: u8 = 6;

/// The code of an assertion a row tests.
pub(super) fn assertion_code(assertion: Assertion) -> u8 {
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

/// The shape of an atomic repeat.
const ATOMIC_REPEAT_SHAPE: u8 = 3;

/// The shape code of a repeat: lazy, greedy, or greedy and atomic.
pub(super) fn repeat_shape(greedy: bool, atomic: bool) -> u8 {
    if !greedy {
        0
    } else if atomic {
        ATOMIC_REPEAT_SHAPE
    } else {
        1
    }
}

/// The lookahead whose body ends at the `LookSucceed` at `pc`: its pc, negativity and end.
pub(super) fn look_of(plan: &NativePlan, pc: u32) -> (u32, bool, u32) {
    plan.insts
        .iter()
        .enumerate()
        .find_map(|(look, inst)| match inst {
            Inst::Look { negative, end } if *end == pc + 1 => Some((look as u32, *negative, *end)),
            _ => None,
        })
        .expect("a LookSucceed ends a lookahead's body")
}

/// The byte offset of the mark of the lookahead `look` (its index in `looks`, the listed
/// lookaheads) in the context.
pub(super) fn mark_slot(looks: &[u32], look: u32) -> u64 {
    looks
        .iter()
        .position(|known| *known == look)
        .expect("a listed lookahead") as u64
        * MARK_BYTES as u64
}

/// The slot of a resume of `kind` at `pc` in the resume table, which has a row per kind and pc.
pub(super) fn resume_slot(kind: u8, pc: u32, count: usize) -> usize {
    usize::from(kind) * count + pc as usize
}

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
    let address = &*program as *const RegexpProgram as u64;
    let holes = row_holes(&rows, address);
    let stencils = stencils_of(&rows)?;
    let (code, offsets) = place_rows(&rows, &stencils, &holes, &looks)?;
    let at = |row: usize| offsets[row];
    Some(Stitched {
        code,
        program,
        tables,
        pc_offsets: (0..count).map(|pc| at(1 + pc)).collect(),
        resume_offsets: resume_offsets(&rows, &offsets, count),
        leaves: [
            accept_row(plan).map_or(at(rows.fail), at),
            at(rows.fail),
            at(rows.overflow),
        ],
    })
}

/// The pcs of the program's lookaheads, in order: a lookahead's mark is at its index here.
fn lookahead_pcs(plan: &NativePlan) -> Vec<u32> {
    plan.insts
        .iter()
        .enumerate()
        .filter_map(|(pc, inst)| matches!(inst, Inst::Look { .. }).then_some(pc as u32))
        .collect()
}

/// The restart mode of the search and the words its row holds: the admission of an admitted
/// restart, and zeros otherwise.
fn restart_words(plan: &NativePlan) -> (u8, [u64; ROW_HOLE_COUNT]) {
    match plan.restarts {
        NativeRestarts::Caller => (codes::RESTART_CALLER, [0; ROW_HOLE_COUNT]),
        NativeRestarts::Every => (codes::RESTART_EVERY, [0; ROW_HOLE_COUNT]),
        NativeRestarts::Admitted(admission) => {
            (codes::RESTART_ADMITTED, admission_words(admission))
        }
    }
}

/// Each row's holes, padded to the stencil's hole count: the record's address, the pc, and the
/// row's operands.
fn row_holes(rows: &RowPlan, address: u64) -> Vec<[u64; HOLES]> {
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

/// The library stencil each row is copied from, or `None` where the library lacks one.
fn stencils_of(rows: &RowPlan) -> Option<Vec<Stencil>> {
    rows.planned
        .iter()
        .map(|row| stitcher::library(&row.name))
        .collect()
}

/// The code offset of each resume by its slot in the resume table, empty where no instruction
/// pushes the resume.
fn resume_offsets(rows: &RowPlan, offsets: &[usize], count: usize) -> Vec<Option<usize>> {
    let mut table = vec![None; codes::RESUME_KINDS * count];
    for (index, slot) in rows.ids.iter().enumerate() {
        table[*slot] = Some(offsets[rows.first_resume + index]);
    }
    table
}

/// The row of the program's accepting `Match`, or `None` where the program has none.
fn accept_row(plan: &NativePlan) -> Option<usize> {
    (0..plan.insts.len())
        .find(|pc| matches!(plan.insts[*pc], Inst::Match))
        .map(|pc| 1 + pc)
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
