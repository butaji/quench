//! A compiled backtracking matcher for the lowered pattern (`Expr`).
//!
//! The ECMAScript pattern semantics are a backtracking search: alternatives in order,
//! quantifiers greedy or lazy, captures reset per iteration and empty iterations rejected
//! once the minimum is met. `match_expr_with` states them as continuation-passing
//! recursion; this matcher runs the same steps as a program over registers, with an
//! explicit stack of choice points and register restores, so a match allocates nothing
//! once its workspace exists.
//!
//! A lookbehind body is compiled to run backward (the spec's `direction` of -1): its
//! sequences right to left, each unit read before the position, its captures closed at the
//! left end. Classes that can match a string of several units are not compiled; such
//! patterns keep the repository matcher.

use std::cell::RefCell;
use std::ops::Range;

mod compile;
pub mod dispatch;
pub mod machine;
pub mod matcher;
pub mod native;
mod possessive;
mod scan;
// The per-instruction semantics over a stage trait; a child module so it sees this module's private items.
#[path = "specialize.rs"]
mod specialize;
mod workspace;
use dispatch::Dispatch;
use matcher::{Admission, AssertionTest};
// The assertion and repeat-shape codes, which the stencil build mounts beside the rows too.
mod codes;
pub use codes::repeat_shape;
// The instructions and unit tests, which the stencil build mounts beside the rows.
mod insts;
pub use insts::{Assertion, Inst, UnitTest};
pub(crate) use insts::{FOLDED_WORD_UNITS, LINE_TERMINATORS, WORD_UNITS};
pub use machine::CAPTURE_REGISTERS;
use native::NativeSlot;
use specialize::{replay, step, Concrete, Cursor, Replay, Step};
pub(crate) use workspace::recycle_captures;
use workspace::{anchored_run_of, class_run_of, AnchoredRun, ClassRun};

use super::{
    canonical, canonical_preimages_of, class_is_single_unit, class_item_matches,
    class_match_widths, class_matches, class_max_width, equal, escape_matches, is_line_terminator,
    literal_finder, merge_flags, Backreference, ClassExpr, ClassItem, ClassKind, Expr, RegExpFlags,
    LiteralFinder, Lookaround, Unit, ASCII_MAX,
};

/// A register holding no position: an unset capture bound.
const UNSET: usize = usize::MAX;
/// The registers a capture takes: its start and its end.
const REGISTERS_PER_CAPTURE: usize = 2;
mod exhaustion;
pub use exhaustion::take_backtrack_exhausted;
use exhaustion::{EXHAUSTED, MAXIMUM_STACK_FRAMES};
use machine::{NO_START, UNBOUNDED};

/// The code units an ASCII bitmap covers.
const ASCII_UNITS: u32 = ASCII_MAX as u32 + 1;

#[path = "backtrack/class_masks.rs"]
mod class_masks;
#[path = "backtrack/lookahead.rs"]
mod lookahead;
#[path = "backtrack/pattern_facts.rs"]
mod pattern_facts;
#[path = "backtrack/run.rs"]
mod run;
#[path = "backtrack/search.rs"]
mod search;
#[path = "backtrack/start_scan.rs"]
mod start_scan;
#[path = "backtrack/start_set.rs"]
mod start_set;
#[path = "backtrack/text.rs"]
mod text;
#[path = "backtrack/units.rs"]
mod units;
use class_masks::*;
use lookahead::*;
use pattern_facts::*;
use prefix::Prefix;
use start_set::*;
use text::*;
use units::*;

/// A backtracking stack entry.
#[derive(Clone, Copy)]
enum Frame {
    Choice {
        pc: u32,
        position: usize,
    },
    Restore {
        register: u32,
        value: usize,
    },
    /// Both bounds of a capture, which every capture write sets together.
    RestoreCapture {
        capture: u32,
        start: usize,
        end: usize,
    },
    /// A greedy `UnitRepeat` that may give back units down to `floor`.
    Greedy {
        pc: u32,
        floor: usize,
        position: usize,
    },
    /// A lazy `UnitRepeat` that may take units up to `ceiling`.
    Lazy {
        pc: u32,
        test: UnitTest,
        ceiling: usize,
        position: usize,
    },
    /// A greedy `UnitRepeatBack` that may give back units up to `ceiling`.
    GreedyBack {
        pc: u32,
        ceiling: usize,
        position: usize,
    },
    /// A lazy `UnitRepeatBack` that may take units down to `floor`.
    LazyBack {
        pc: u32,
        test: UnitTest,
        floor: usize,
        position: usize,
    },
    /// The bottom of one run: a search, or a lookaround body.
    Barrier,
}

/// The positions a search may start a match at, through `last`.
#[derive(Clone, Copy)]
struct Search {
    last: usize,
}

/// A match: the start and end positions and each capture's positions.
pub(crate) struct Found {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) captures: Vec<Option<Range<usize>>>,
}

pub(crate) struct Program {
    instructions: Box<[Inst]>,
    sets: Box<[MatchSet]>,
    /// Capture index lists for `ResetCaptures` and `Backreference`.
    lists: Box<[u32]>,
    /// The starts of guarded bodies, for `GuardedSplit`.
    guards: Box<[Admission<UnitTest>]>,
    dispatches: Box<[Dispatch]>,
    /// The classes of strings `Inst::ClassWidths` matches.
    classes: Box<[StringClass]>,
    capture_count: usize,
    register_count: usize,
    /// Where matches can start; `None` where any position can.
    starts: Option<MatchStarts>,
    /// How an ASCII subject's scan finds the next of `starts`' units; derived from them once
    /// here, as the set algebra that builds `starts` never scans. Only their ASCII part
    /// matters there: an ASCII subject holds no other unit.
    scan: AsciiScan,
    /// The literal units every match begins with, searched for directly in ASCII subjects.
    prefix: Option<Prefix>,
    /// The ASCII units each of a match's first units can be (`Lookahead`), tested at a start
    /// the scan found in an ASCII subject before a run; `None` where only the first is known.
    lookahead: Option<Box<Lookahead>>,
    /// Where a run starts once the prefix scan has found its units: past the prefix's
    /// `Inst::Unit`s, at this pc and this many units on. `None` when no scan proves them,
    /// as an `anchored` search's single start, which no scan finds.
    entry: Option<u32>,
    /// Whether a match can only start at the subject's start (`Starts::only_at_start` with
    /// `at_start`); one with neither start can never match, which the run finds at once.
    anchored: bool,
    /// For an `anchored` pattern, a superset of the units its match consumes first at the
    /// subject's start (`anchored_first_units`), so a search whose first unit is outside it
    /// fails without a run; `None` where no such set is known.
    /// Boxed, as only anchored patterns have one and each program carries the field (with
    /// `Beyond::Class` boxed, V8-v7 RegExp's 237 patterns: 309 -> 285 KiB live, `Regex` 464 ->
    /// 400 bytes; x86_64, 2026-10-25).
    anchored_first: Option<Box<MatchSet>>,
    /// The length of `prefix` when it is the whole pattern and the pattern has no captures:
    /// an ASCII subject's match is then where the search finds it, with no run. A folded
    /// prefix holds this only in an ASCII subject, whose units have no other case forms
    /// (the Kelvin sign and long s are past ASCII); other subjects run the program.
    literal_length: Option<usize>,
    /// The unit test a pattern of one unbounded greedy `+` repeat is (`class_run_of`).
    class_run: Option<Box<ClassRun>>,
    /// The whole-subject test a pattern of one unit repeat between anchors is (`anchored_run_of`).
    anchored_run: Option<AnchoredRun>,
    /// The program's native search once it is hot (`native::NativeSlot`).
    native: NativeSlot,
    /// The test of the atomic repeat a run begins with, where a failed run from a start fails
    /// from every start up to the end of the units it passes (`possessive::restart_skip`).
    restart_skip: Option<UnitTest>,
    /// The leading run's test and the byte after it (`possessive::run_then_literal`): starts
    /// are found from occurrences of the byte (`inner_literal_start`).
    inner_literal: Option<(UnitTest, u8)>,
}

/// The compiled form of a construct this matcher does not run.
struct Unsupported;

mod string_class;
use string_class::StringClass;

#[derive(Default)]
struct Compiler {
    instructions: Vec<Inst>,
    sets: Vec<MatchSet>,
    lists: Vec<u32>,
    guards: Vec<Admission<UnitTest>>,
    dispatches: Vec<Dispatch>,
    classes: Vec<StringClass>,
    registers: u32,
    /// Bodies being compiled that one path may run more than once, or whose registers a
    /// caller keeps across their run: loops with more than one iteration and lookarounds.
    /// Outside them, a group runs at most once per path.
    repeated: u32,
    /// The latest pc read as a position (`pc`), which a jump may target: an instruction there
    /// starts afresh rather than joining the one before it.
    observed: std::cell::Cell<u32>,
    /// Whether the body being compiled runs backward (a lookbehind's, outside any nested
    /// lookahead).
    backward: bool,
}

impl Compiler {
    fn emit(&mut self, instruction: Inst) -> u32 {
        self.instructions.push(instruction);
        self.instructions.len() as u32 - 1
    }

    fn pc(&self) -> u32 {
        let pc = self.instructions.len() as u32;
        self.observed.set(pc);
        pc
    }

    /// The instruction before the next one, where no position read since could target the
    /// next one, so the next one may join it.
    fn joinable_last(&mut self) -> Option<&mut Inst> {
        if self.observed.get() == self.instructions.len() as u32 {
            return None;
        }
        self.instructions.last_mut()
    }

    fn register(&mut self) -> u32 {
        self.registers += 1;
        self.registers - 1
    }

    fn list(&mut self, items: impl IntoIterator<Item = usize>) -> Result<(u32, u32), Unsupported> {
        let first = self.lists.len() as u32;
        for item in items {
            self.lists
                .push(u32::try_from(item).map_err(|_| Unsupported)?);
        }
        Ok((first, self.lists.len() as u32 - first))
    }

    /// A split to `alternative` before a body `expr`, guarded by the body's starts when
    /// they are known.
    fn split(&mut self, alternative: u32, body: &Expr, flags: RegExpFlags) -> Inst {
        // A guard tests the unit at the position, which a backward body reads last.
        if self.backward {
            return Inst::Split { alternative };
        }
        match starts(body, flags) {
            Some(Starts {
                at_start,
                at_end,
                units,
                ..
            }) => {
                let units = self.add_set(units);
                self.guards.push(Admission {
                    at_start,
                    at_end,
                    units,
                });
                Inst::GuardedSplit {
                    alternative,
                    guard: self.guards.len() as u32 - 1,
                }
            }
            None => Inst::Split { alternative },
        }
    }

    fn add_set(&mut self, set: UnitSet) -> UnitTest {
        self.sets.push(set.into());
        UnitTest::Set(self.sets.len() as u32 - 1)
    }

    fn set(&mut self, beyond: Beyond) -> UnitTest {
        self.add_set(UnitSet::new(beyond))
    }

    /// The test of a single-unit expression, if `expr` is one.
    fn unit_test(&mut self, expr: &Expr, flags: RegExpFlags) -> Result<Option<UnitTest>, Unsupported> {
        Ok(Some(match expr {
            Expr::Literal(value) if !flags.contains(RegExpFlags::IGNORE_CASE) => UnitTest::Exact(*value),
            Expr::Literal(value) => self.set(Beyond::Literal {
                value: *value,
                unicode: flags.contains(RegExpFlags::UNICODE),
            }),
            Expr::Dot => self.set(Beyond::Dot {
                dot_all: flags.contains(RegExpFlags::DOT_ALL),
            }),
            Expr::Class(class) if class_is_single_unit(class) => {
                self.set(Beyond::class(class, flags.contains(RegExpFlags::IGNORE_CASE), flags.contains(RegExpFlags::UNICODE)))
            }
            _ => return Ok(None),
        }))
    }
}

impl Program {
    /// The program for `expr`, or `None` when it uses a construct this matcher does not run.
    pub(crate) fn compile(expr: &Expr, flags: RegExpFlags, capture_count: usize) -> Option<Self> {
        let mut compiler = code_of(expr, flags, capture_count)?;
        let mut prefix = Vec::new();
        let whole_literal = literal_prefix(expr, flags, &mut prefix);
        let (starts, anchored, scan) = start_facts(expr, flags);
        let entry = prefix_entry(prefix.len(), anchored, &compiler.instructions);
        let class_run = class_run_of(&compiler.instructions, &compiler.sets, capture_count);
        let (restart_skip, inner_literal) =
            possessive_plan(&mut compiler, anchored || !prefix.is_empty());
        Some(Self {
            class_run,
            restart_skip,
            inner_literal,
            sets: std::mem::take(&mut compiler.sets).into_boxed_slice(),
            anchored_run: anchored_run_of(&compiler.instructions, capture_count),
            native: NativeSlot::default(),
            instructions: compiler.instructions.into_boxed_slice(),
            lists: compiler.lists.into_boxed_slice(),
            guards: compiler.guards.into_boxed_slice(),
            dispatches: compiler.dispatches.into_boxed_slice(),
            classes: compiler.classes.into_boxed_slice(),
            capture_count,
            register_count: compiler.registers as usize,
            anchored,
            anchored_first: anchored_first_set(expr, flags, anchored),
            scan,
            starts: starts.map(MatchStarts::from),
            literal_length: (whole_literal && capture_count == 0 && !prefix.is_empty())
                .then_some(prefix.len()),
            lookahead: if prefix.is_empty() {
                Lookahead::of(expr, flags)
            } else {
                None
            },
            prefix: Prefix::of(&prefix),
            entry,
        })
    }
}

mod prefix;
#[cfg(test)]
mod tests;
use prefix::{literal_prefix, sequence_consuming_starts};
