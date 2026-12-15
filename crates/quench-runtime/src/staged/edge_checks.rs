//! TypeScript declared parameter types as facts of a closed solve. A declared type is no proof (TypeScript is
//! unsound), so each call edge into a declared parameter is decided here: an argument the declaration already holds
//! for is proven, one disjoint from it narrows nothing, and one that overlaps it is met with it and recorded as an
//! `EdgeCheck`. The check is the one test of the argument a lowering may emit, and only the solve makes one.

use super::abstract_frame::Slot;
use super::abstract_program::Calls;
use super::declared_checks::{ARRAY, BOOLEAN, FUNCTION, NULL, NUMBER, OBJECT, OBJECT_PLAIN, STRING, UNDEFINED};
use super::program_set::ProgramSet;
use super::proofs::RepProof;
use super::value_encoding::ValueLayout;
use crate::typed_ir::{ANY_LANGUAGES, Type};

/// The word `null` holds in a word home (`ValueLayout`'s `null` is 0 in a word, `undefined` is `UNDEFINED_WORD`).
const NULL_WORD: i64 = 0;
/// The word `undefined` holds in a word home.
const UNDEFINED_WORD: i64 = ValueLayout::UNDEFINED_WORD;
/// The languages a record pointer holds in a word home. Their class words are not the closed encoding's yet, so a
/// set that holds one of them is `EdgeTest::Untested` in a word home.
const RECORDS: u16 = OBJECT | FUNCTION | STRING | ARRAY | OBJECT_PLAIN;
/// The languages a Number-or-absent home holds: a Number, or the `null` or `undefined` its absent word names.
const ABSENTABLE: u16 = NUMBER | NULL | UNDEFINED;

/// A test the lowering must make of argument `argument` of the call at `pc` in function `caller`: the argument must
/// hold one of the language types of `declared`, the parameter's TypeScript type. Sealed: the fields are private and
/// only `parameter_entry` constructs one, so a lowering reads the tests the solve proved it needs and no others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeCheck {
    caller: u32,
    pc: u32,
    argument: u16,
    declared: Type,
}

/// The test a call edge's argument word takes against its declared languages, decided from the argument's
/// representation (`EdgeCheck::test`). The driver emits it: `Holds` emits nothing, `Never` raises unconditionally,
/// `WordIn` passes where the word is one of its constants, and `Untested` names a test the closed encoding does not
/// make yet, which refuses the call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EdgeTest {
    /// The representation proves the declared languages: nothing is tested.
    Holds,
    /// No value of the representation holds a declared language: the call raises unconditionally.
    Never,
    /// The word is one of these constants: `null` (0) and `undefined` (`UNDEFINED_WORD`) in a word home.
    WordIn(Vec<i64>),
    /// A test the closed word encoding does not make yet: a record's class, or a static value.
    Untested,
}

impl EdgeCheck {
    /// The test an argument held at `rep` takes against this check's declared languages.
    pub fn test(&self, rep: RepProof) -> EdgeTest {
        test_of(self.declared.language_bits().unwrap_or(0), rep)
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
fn possible_languages(rep: RepProof) -> Option<u16> {
    Some(match rep {
        RepProof::Int32 | RepProof::Float64 => NUMBER,
        RepProof::Optional | RepProof::MaybeNumber => ABSENTABLE,
        RepProof::Byte => BOOLEAN,
        RepProof::Word => NULL | UNDEFINED | RECORDS,
        RepProof::Static => return None,
    })
}

/// The test of a value held at `rep` against the declared languages `bits`: `Holds` where every language it may hold is
/// declared, `Never` where none is, and else the word test of its home.
fn test_of(bits: u16, rep: RepProof) -> EdgeTest {
    match possible_languages(rep) {
        None => EdgeTest::Untested,
        Some(possible) if possible & !bits == 0 => EdgeTest::Holds,
        Some(possible) if possible & bits == 0 => EdgeTest::Never,
        Some(_) => word_test(bits, rep),
    }
}

/// The test of a value that is partly declared, in its home: only a word home has one (its `null` and `undefined`
/// words), and only where no record language is declared, since a record's class is not tested yet.
fn word_test(bits: u16, rep: RepProof) -> EdgeTest {
    if rep != RepProof::Word || bits & RECORDS != 0 {
        return EdgeTest::Untested;
    }
    let words: Vec<i64> = [(NULL, NULL_WORD), (UNDEFINED, UNDEFINED_WORD)]
        .into_iter()
        .filter(|&(language, _)| bits & language != 0)
        .map(|(_, word)| word)
        .collect();
    if words.is_empty() { EdgeTest::Never } else { EdgeTest::WordIn(words) }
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

    /// The checks the body just solved recorded, which its `Solved` keeps (`Solved::edge_checks`).
    pub(super) fn take_edges(&mut self) -> Vec<EdgeCheck> {
        std::mem::take(&mut self.edges)
    }
}
