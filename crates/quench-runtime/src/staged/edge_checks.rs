//! TypeScript declared parameter types as facts of a closed solve. A declared type is no proof (TypeScript is
//! unsound), so each call edge into a declared parameter is decided here: an argument the declaration already holds
//! for is proven, one disjoint from it narrows nothing, and one that overlaps it is met with it and recorded as an
//! `EdgeCheck`. The check is the one test of the argument a lowering may emit, and only the solve makes one.

use super::Stage;
use super::abstract_frame::Slot;
use super::abstract_program::Calls;
use super::abstract_stage::Abstract;
use super::declared_checks::{ARRAY, BOOLEAN, FUNCTION, NULL, NUMBER, OBJECT, OBJECT_PLAIN, STRING, UNDEFINED};
use super::error_class::{CLASS_WORD, ErrorClass, ErrorClasses};
use super::optic::Lens;
use super::program_set::ProgramSet;
use super::proofs::ClosedRep;
use super::sealed::{Held, Place};
use super::value_encoding::ValueLayout;
use crate::typed_ir::{ANY_LANGUAGES, Type};

/// The languages a record pointer holds in a word home. Their class words are not the closed encoding's yet, so a
/// set that holds one of them is `EdgeTest::Untested` in a word home.
const RECORDS: u16 = OBJECT | FUNCTION | STRING | ARRAY | OBJECT_PLAIN;
/// The languages a Number-or-absent home holds: a Number, or the `null` or `undefined` its absent word names.
const ABSENTABLE: u16 = NUMBER | NULL | UNDEFINED;

/// A test the lowering must make of argument `argument` of the call at `pc` in function `caller`: the argument must
/// hold one of the language types of `declared`, the parameter's TypeScript type. Sealed: the fields are private and
/// only `parameter_entry` constructs one, so a lowering reads the tests the solve proved it needs and no others. Linear:
/// the solve's table mints a fresh check per query (`Proofs::edge_check_at`), and the check is moved into its reader.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct EdgeCheck {
    caller: u32,
    pc: u32,
    argument: u16,
    declared: Type,
    /// The Error classes of every record the argument may hold, where it may hold only Error records.
    records: Option<ErrorClasses>,
}

/// The test a call edge's argument word takes against its declared languages, decided from the argument's
/// representation (`EdgeCheck::test`). The driver emits it: `Holds` emits nothing, `Never` raises unconditionally,
/// `WordIn` passes where the word is one of its constants, `ClassIn` passes where the word is one of the constants
/// `nullish` or a record whose class word is one of `classes` (the record's first word, `error_class::CLASS_WORD`), and
/// `Untested` names a test the closed encoding does not make, which refuses the call. Linear: the driver spends it.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub enum EdgeTest {
    /// The representation proves the declared languages: nothing is tested.
    Holds,
    /// No value of the representation holds a declared language: the call raises unconditionally.
    Never,
    /// The word is one of these constants: `null` (0) and `undefined` (`UNDEFINED_WORD`) in a word home.
    WordIn(Vec<i64>),
    /// A word that is a record of Error classes, or one of the `nullish` constants: a record passes where its class word
    /// is one of `classes`.
    ClassIn { nullish: Vec<i64>, classes: Vec<i64> },
    /// A test the closed word encoding does not make: a static value, or a record whose class is not known.
    Untested,
}

/// The condition that `word` meets `test`, computed through the stage's own operations so every tier lowers the test the
/// same way. `WordIn` holds where the word is one of its constants; `ClassIn` holds where it is one of `nullish`, or a
/// record whose class word is one of `classes`. `None` for the tests that name no word condition (`Holds`, `Never`,
/// `Untested`), which the caller decides without a word.
pub fn edge_cond<S: Stage>(stage: &mut S, test: &EdgeTest, word: S::Word) -> Option<S::Cond> {
    match test {
        EdgeTest::WordIn(words) => Some(word_in(stage, word, words)),
        EdgeTest::ClassIn { nullish, classes } => Some(class_in(stage, word, nullish, classes)),
        EdgeTest::Holds | EdgeTest::Never | EdgeTest::Untested => None,
    }
}

/// Whether `word` is one of `words`, a chain of equal compares; never where there are none.
fn word_in<S: Stage>(stage: &mut S, word: S::Word, words: &[i64]) -> S::Cond {
    words.iter().fold(never(stage), |found, &bits| {
        let constant = stage.constant(bits as u64);
        let is = stage.eq(word, constant);
        stage.any(found, is)
    })
}

/// Whether `word` is one of `nullish`, or a record whose class word is one of `classes`. A record is only read past
/// its own test: `choose` loads the class word on the record arm alone, so a `null` or `undefined` word is never read.
fn class_in<S: Stage>(stage: &mut S, word: S::Word, nullish: &[i64], classes: &[i64]) -> S::Cond {
    let undefined = stage.constant(ValueLayout::UNDEFINED_WORD as u64);
    let record = stage.ult(undefined, word);
    let class_word = stage.choose(
        record,
        |stage| Place::word(CLASS_WORD, Held::Word).field_lens().get(stage, word),
        |stage| stage.constant(0),
    );
    let by_class = word_in(stage, class_word, classes);
    let by_nullish = word_in(stage, word, nullish);
    stage.pick(record, by_class, by_nullish)
}

/// A condition that never holds: `0` is not `1`.
fn never<S: Stage>(stage: &mut S) -> S::Cond {
    let (zero, one) = (stage.constant(0), stage.constant(1));
    stage.eq(zero, one)
}

impl EdgeCheck {
    /// A fresh check of the same call, minted from the solve's table on each query (`Proofs::edge_check_at`).
    pub(in crate::staged) fn mint(&self) -> Self {
        Self { caller: self.caller, pc: self.pc, argument: self.argument, declared: self.declared, records: self.records }
    }

    /// The test an argument held at `rep` takes against this check's declared languages. A fresh test per query.
    pub fn test(&self, rep: ClosedRep) -> EdgeTest {
        test_of(self.declared.language_bits().unwrap_or(0), rep, self.records)
    }

    /// The global function whose call this tests.
    pub fn caller(&self) -> u32 {
        self.caller
    }

    /// The pc of the call in `caller`.
    pub fn pc(&self) -> u32 {
        self.pc
    }

    /// The argument index the test reads.
    pub fn argument(&self) -> u16 {
        self.argument
    }

    /// The declared type the argument must hold.
    pub fn declared(&self) -> Type {
        self.declared
    }
}

/// How an argument's type stands to a declared language set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relation {
    /// Every value of the argument holds a declared language type: the edge proves the declaration.
    Proven,
    /// No value of the argument holds one: the declaration narrows nothing, and nothing is tested.
    Disjoint,
    /// Some values hold a declared type and some do not: the callee enters with `met`, and the call is tested.
    Overlap { met: Type },
}

/// The languages a value held at `rep` may hold, a superset of what the solve proved it holds: a word home holds
/// `null`, `undefined` or a record (a solve refuses any other word), so no word is `Any`. `None` for a static value,
/// which the build holds whole and no word test decides.
fn possible_languages(rep: ClosedRep) -> Option<u16> {
    Some(match rep {
        ClosedRep::Int32 | ClosedRep::Float64 | ClosedRep::Tagged => NUMBER,
        ClosedRep::Optional | ClosedRep::MaybeNumber => ABSENTABLE,
        ClosedRep::Byte => BOOLEAN,
        ClosedRep::MaybeByte => BOOLEAN | NULL | UNDEFINED,
        ClosedRep::Word => NULL | UNDEFINED | RECORDS,
        ClosedRep::Static => return None,
    })
}

/// The test of a value held at `rep` against the declared languages `bits`: `Holds` where every language it may hold is
/// declared, `Never` where none is, and else the word test of its home. `records` are the Error classes of the records
/// it may hold, where it may hold only Error records (`error_records`).
fn test_of(bits: u16, rep: ClosedRep, records: Option<ErrorClasses>) -> EdgeTest {
    match possible_languages(rep) {
        None => EdgeTest::Untested,
        Some(possible) if possible & !bits == 0 => EdgeTest::Holds,
        Some(possible) if possible & bits == 0 => EdgeTest::Never,
        Some(_) => word_test(bits, rep, records),
    }
}

/// The constant words of the `null` and `undefined` languages `bits` declares, in a word home. Built once per
/// edge test at solve time (`EdgeTest`'s owned lists), not per operation.
#[cold]
fn nullish_words(bits: u16) -> Vec<i64> {
    [(NULL, ValueLayout::NULL_WORD), (UNDEFINED, ValueLayout::UNDEFINED_WORD)]
        .into_iter()
        .filter(|&(language, _)| bits & language != 0)
        .map(|(_, word)| word)
        .collect()
}

/// The test of a value that is partly declared, in its home: only a word home has one. Its `null` and `undefined` words
/// are constants; a record is tested by its class where its Error classes are known (`error_test`), and an unknown
/// record's class is not tested yet.
fn word_test(bits: u16, rep: ClosedRep, records: Option<ErrorClasses>) -> EdgeTest {
    if rep != ClosedRep::Word {
        return EdgeTest::Untested;
    }
    match records {
        Some(classes) => error_test(bits, classes),
        None if bits & RECORDS != 0 => EdgeTest::Untested,
        None => words_test(nullish_words(bits)),
    }
}

/// The test of a word that is `null`, `undefined` or one of the constants `words`: `Never` where there are none.
fn words_test(words: Vec<i64>) -> EdgeTest {
    if words.is_empty() { EdgeTest::Never } else { EdgeTest::WordIn(words) }
}

/// The test of a word that is `null`, `undefined` or a record of the Error classes `classes`. An Error record is an
/// object, so the declared object language accepts every class; a declared plain object alone is not decided here.
/// Built once per edge at solve time, so its owned class list is setup, not a per-operation allocation.
#[cold]
fn error_test(bits: u16, classes: ErrorClasses) -> EdgeTest {
    if bits & OBJECT_PLAIN != 0 && bits & OBJECT == 0 {
        return EdgeTest::Untested;
    }
    let accepted = if bits & OBJECT != 0 { classes } else { ErrorClasses::default() };
    let nullish = nullish_words(bits);
    if nullish.is_empty() && accepted == ErrorClasses::default() {
        return EdgeTest::Never;
    }
    let class_words: Vec<i64> = accepted.classes().map(|class: ErrorClass| class.word() as i64).collect();
    EdgeTest::ClassIn { nullish, classes: class_words }
}

/// The Error classes of the records `argument` may hold, where it holds records and every one is an Error record.
fn error_records(stage: &Abstract, argument: Slot) -> Option<ErrorClasses> {
    let sites = stage.sites(argument.value);
    if sites.is_empty() {
        return None;
    }
    sites.iter().try_fold(ErrorClasses::default(), |set, &site| Some(set.with(stage.error_class(site)?)))
}

/// The relation of `argument` to the declared language set `bits`. `retain_languages` is the meet of a type with a
/// language set, so the argument is proven exactly where the meet leaves it unchanged.
fn relation(argument: Type, bits: u16) -> Relation {
    let met = argument.retain_languages(bits);
    if met == argument {
        Relation::Proven
    } else if met == Type::NEVER {
        Relation::Disjoint
    } else {
        Relation::Overlap { met }
    }
}

/// The declared language set of parameter `parameter` of function `global`, where it names a closed, non-empty set.
fn declared_bits(set: &ProgramSet<'_>, global: u32, parameter: u16) -> Option<u16> {
    let bits = *set.record(global).declared_parameters().get(usize::from(parameter))?;
    (bits != ANY_LANGUAGES && bits != 0).then_some(bits)
}

/// The entry value of parameter `parameter` of function `callee`, as the call edge `at` (the caller's body and pc)
/// passes `argument`. A proven or disjoint argument enters as passed. An overlapping one enters met with the declared
/// type, and the edge records the test that makes the meet hold.
pub(super) fn parameter_entry(
    stage: &Abstract,
    calls: &mut Calls,
    set: &ProgramSet<'_>,
    callee: u32,
    (parameter, argument): (u16, Slot),
    at: (u32, u32),
) -> Slot {
    let Some(bits) = declared_bits(set, callee, parameter) else {
        return argument;
    };
    match relation(argument.ty, bits) {
        Relation::Proven | Relation::Disjoint => argument,
        Relation::Overlap { met } => {
            let declared = Type::languages(bits);
            let check = EdgeCheck {
                caller: calls.source(at.0),
                pc: at.1,
                argument: parameter,
                declared,
                records: error_records(stage, argument),
            };
            calls.record_edge_check(check);
            Slot { ty: met, ..argument }
        }
    }
}

impl Calls {
    /// Records `check` for the body being solved, once however many times its call row is realized.
    pub(super) fn record_edge_check(&mut self, check: EdgeCheck) {
        if !self.edges.contains(&check) {
            self.edges.push(check);
        }
    }

    /// Whether the body being solved, whose source is `source`, tests the call at `pc` (`record_edge_check`): a failed
    /// test raises a TypeError, so the call's handler binds an Error record. An escape-analysis query of the solve,
    /// asked once per call site while the body is solved, not per operation.
    #[cold]
    pub(super) fn tests_edge(&self, source: u32, pc: usize) -> bool {
        self.edges.iter().any(|check| check.caller() == source && check.pc() as usize == pc)
    }

    /// The checks the body just solved recorded, which its `Solved` keeps (`Solved::edge_checks`).
    pub(super) fn take_edges(&mut self) -> Vec<EdgeCheck> {
        std::mem::take(&mut self.edges)
    }
}
