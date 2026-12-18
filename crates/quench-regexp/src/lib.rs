//! Repository-owned ECMAScript RegExp parser, IR, and interpreter.
//!
//! OXC supplies syntax facts; the VM owns the executable representation. A
//! guarded compiled backend is retained for supported patterns, with the
//! repository-owned matcher as the complete semantic fallback.

use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_diagnostics::OxcDiagnostic;
use oxc_regular_expression::{ast, is_stack_exhaustion, LiteralParser, Options};

mod ascii_search;

mod flags;
pub use flags::{FlagError, RegExpFlags};

pub mod backtrack;

mod emoji_zwj;

mod range_search;

pub use range_search::{LiteralMatches, RangeSearcher};
mod stack;

#[path = "lib/chars.rs"]
mod chars;
#[path = "lib/class_match.rs"]
mod class_match;
#[path = "lib/ir.rs"]
mod ir;
#[path = "lib/literals.rs"]
mod literals;
#[path = "lib/lowering.rs"]
mod lowering;
#[path = "lib/properties.rs"]
mod properties;
#[path = "lib/regex.rs"]
mod regex;
#[path = "lib/source.rs"]
mod source;
#[path = "lib/string_props.rs"]
mod string_props;
#[path = "lib/subject.rs"]
mod subject;

use chars::*;
use class_match::*;
use ir::*;
use literals::*;
use lowering::*;
use properties::*;
use source::*;
use string_props::*;
use subject::*;

pub use lowering::{decode_identifier_escapes, identifier_name, UNICODE_ESCAPE_DIGITS};
pub use properties::{compile_property_matcher, property_matches, PropertyMatcher};
pub use source::validate_property_escapes;
pub use subject::{Subject, INLINE_SUBJECT_BYTES};

pub const fn is_ecma_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// Why a pattern was refused: a syntax or early error, or the recursion budget ran out while
/// checking it (`stack::validate`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegExpError {
    Syntax(String),
    StackExhausted,
}

impl From<OxcDiagnostic> for RegExpError {
    fn from(error: OxcDiagnostic) -> Self {
        if is_stack_exhaustion(&error) {
            Self::StackExhausted
        } else {
            Self::Syntax(error.to_string())
        }
    }
}

impl From<String> for RegExpError {
    fn from(message: String) -> Self {
        Self::Syntax(message)
    }
}

impl std::fmt::Display for RegExpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Syntax(message) => f.write_str(message),
            Self::StackExhausted => f.write_str(quench_stack::STACK_EXHAUSTED_MESSAGE),
        }
    }
}

#[derive(Clone)]
pub struct Match {
    pub range: Range<usize>,
    pub captures: Vec<Option<Range<usize>>>,
    named: Vec<String>,
}

impl Match {
    pub fn native(range: Range<usize>) -> Self {
        Self {
            range,
            captures: Vec::new(),
            named: Vec::new(),
        }
    }

    pub fn start(&self) -> usize {
        self.range.start
    }
    pub fn end(&self) -> usize {
        self.range.end
    }
    pub fn groups(&self) -> impl Iterator<Item = Option<Range<usize>>> + '_ {
        std::iter::once(Some(self.range.clone())).chain(self.captures.iter().cloned())
    }
    /// Drops this match, handing its captures vector to the next match found on this thread.
    pub fn recycle(self) {
        backtrack::recycle_captures(self.captures);
    }

    pub fn named_groups(&self) -> impl Iterator<Item = (&str, Option<Range<usize>>)> + '_ {
        self.named
            .iter()
            .enumerate()
            .filter(|(_, name)| !name.is_empty())
            .map(|(index, name)| (name.as_str(), self.captures.get(index).cloned().flatten()))
    }
}

pub struct Matches {
    item: Option<Match>,
}

impl Iterator for Matches {
    type Item = Match;
    fn next(&mut self) -> Option<Self::Item> {
        self.item.take()
    }
}

pub use backtrack::Assertion;

// The projection seal, which the rows' stages name as `crate::projection` in every build that mounts them.
use backtrack::{Latin1, FOLDED_WORD_UNITS, LINE_TERMINATORS, WORD_UNITS};

use quench_stack::{
    lazy::{Block, Lazy},
    projection,
};

mod canonical;

use canonical::{canonical, ASCII_MAX};

pub struct Regex {
    /// The complete matcher's program, lowered when it first runs. A pattern the byte
    /// backend serves matches ASCII subjects without it, so it may never be needed.
    complete: Lazy<CompleteMatcherBlock>,
    /// The normalized source `complete` and its tree lower from.
    source: Box<str>,
    flags: RegExpFlags,
    /// Whether `flags` is a Unicode mode (`u` or `v`), where a subject is read by code point.
    unicode: bool,
    capture_names: Vec<String>,
    has_named_groups: bool,
}

/// The repository matcher's form of a pattern.
struct CompleteMatcher {
    /// Literal units every match consumes contiguously (`required_literal`); empty if none.
    required_literal: Box<[u32]>,
    /// The most code points a match consumes before `required_literal`'s first unit (`None`
    /// where unbounded). The leftmost match holding a hit of the literal starts no earlier than
    /// the hit less this (`Regex::ascii_begin`).
    literal_reach: Option<usize>,
    /// The micro-VM's program (`backtrack::Program`): every search of the pattern runs it.
    backtracking: backtrack::Program,
    /// `backtracking` without its captures, for a search that reads only the match's bounds
    /// (`Regex::find_range_ascii`): `None` where the pattern has no captures, or has a
    /// backreference, whose match reads them.
    bounds: Option<backtrack::Program>,
    /// `required_literal` as bytes, when every unit is ASCII.
    required_bytes: Option<LiteralFinder>,
    /// `required_literal` as the native-endian bytes of its code units, which a UTF-16
    /// subject's search looks for (`contains_code_unit_bytes`); `None` when it is empty or a
    /// unit lies past UTF-16, where it occurs in no code-unit text. Built by the first such
    /// search (`CompleteMatcher::required_wide`): most programs search only ASCII subjects,
    /// and a finder is several hundred bytes (110 of V8-v7 RegExp's 237 patterns had one).
    required_wide: Lazy<WideLiteralFinder>,
    /// `required_literal` as Latin-1 bytes, which a Latin-1 subject's search looks for with
    /// memchr: `None` where it is empty or a unit lies past Latin-1, where no Latin-1 text
    /// holds it. Built by the first such search (`CompleteMatcher::required_latin1`), as
    /// `required_wide` is, and unlike `required_bytes` it is kept even where the program's own
    /// prefix search finds the literal, since a Latin-1 subject's bytes give that search no
    /// scan.
    required_latin1: Lazy<Latin1LiteralFinder>,
    /// The finder of a pattern that is its literal alone (`range_search::literal_run`).
    literal_run: range_search::LiteralRun,
    /// The fewest code points any match consumes (`min_length`). A code point is at least
    /// one unit of any subject, so a search with fewer units left has no match.
    min_length: usize,
    /// Whether some path through the pattern matches the empty string unconditionally: with
    /// no assertion, lookaround or backreference on it. A search from any position then
    /// succeeds at that position (`Regex::matches_at_every_start`).
    empty_everywhere: bool,
}

struct Latin1LiteralFinder;

impl Block for Latin1LiteralFinder {
    type Source = ();
    type Ready = Option<LiteralFinder>;
    type Ctx<'c> = &'c [u32];
    type Error = std::convert::Infallible;

    fn materialize((): &(), required: &[u32]) -> Result<Self::Ready, Self::Error> {
        let bytes = required
            .iter()
            .map(|unit| u8::try_from(*unit).ok())
            .collect::<Option<Vec<u8>>>();
        Ok(bytes
            .filter(|bytes| !bytes.is_empty())
            .map(|bytes| literal_finder(&bytes)))
    }
}

struct WideLiteralFinder;

impl Block for WideLiteralFinder {
    type Source = ();
    type Ready = Option<LiteralFinder>;
    type Ctx<'c> = &'c [u32];
    type Error = std::convert::Infallible;

    fn materialize((): &(), required: &[u32]) -> Result<Self::Ready, Self::Error> {
        Ok(code_unit_bytes(required).map(|bytes| literal_finder(&bytes)))
    }
}

/// A searcher for a literal byte run. The searcher is several hundred bytes, so it is boxed:
/// most patterns have no such literal, and theirs need not carry the space.
pub(crate) type LiteralFinder = Box<memchr::memmem::Finder<'static>>;

pub(crate) fn literal_finder(bytes: &[u8]) -> LiteralFinder {
    Box::new(memchr::memmem::Finder::new(bytes).into_owned())
}

impl CompleteMatcher {
    /// Whether the required-literal prefilter proves a search finds nothing: the search is not
    /// sticky (a sticky search tests one position, where the literal check costs more than the
    /// match), the pattern has a required literal, and `contains` (the subject's own form of the
    /// containment test) says the searched rest lacks it. The one prefilter rule of every subject form.
    fn prefilter_rejects(&self, sticky: bool, contains: impl FnOnce(&Self) -> bool) -> bool {
        !sticky && !self.required_literal.is_empty() && !contains(self)
    }

    /// `required_wide`, built on first use.
    fn required_wide(&self) -> Option<&LiteralFinder> {
        self.required_wide.get(&self.required_literal).as_ref()
    }

    /// `required_latin1`, built on first use.
    fn required_latin1(&self) -> Option<&LiteralFinder> {
        self.required_latin1.get(&self.required_literal).as_ref()
    }

    /// Lowers a parsed pattern whose capture names are `names`.
    fn lower(pattern: &ast::Pattern<'_>, source: &str, names: &[String], flags: RegExpFlags) -> Self {
        let program = lower_tree(pattern, source, names);
        let backtracking = backtrack::Program::compile(&program, flags, names.len())
            .expect("every pattern compiles to the VM");
        let bounds = (!names.is_empty() && !has_backreference(&program)).then(|| {
            backtrack::Program::compile(&without_captures(&program), flags, 0)
                .expect("every pattern compiles to the VM")
        });
        let RequiredLiteral {
            units: required_literal,
            reach: literal_reach,
        } = required_literal(&program, flags);
        let required_bytes = required_finder(&required_literal, &backtracking);
        // An ahead image's searches of the pattern, where it holds them (`backtrack::native::register_ahead`).
        backtracking.adopt_ahead((source.into(), flags.0, false));
        if let Some(bounds) = &bounds {
            bounds.adopt_ahead((source.into(), flags.0, true));
        }
        let min_length = min_length(&program);
        let empty_everywhere = empty_everywhere(&program);
        let literal_run = range_search::LiteralRun::of(&program, &required_literal);
        Self {
            required_literal,
            literal_reach,
            backtracking,
            bounds,
            required_bytes,
            required_wide: Lazy::default(),
            required_latin1: Lazy::default(),
            literal_run,
            min_length,
            empty_everywhere,
        }
    }
}

struct CompleteMatcherBlock;

impl Block for CompleteMatcherBlock {
    type Source = ();
    type Ready = CompleteMatcher;
    type Ctx<'c> = (&'c str, &'c [String], RegExpFlags);
    type Error = std::convert::Infallible;

    fn materialize(
        (): &(),
        (source, names, flags): (&str, &[String], RegExpFlags),
    ) -> Result<CompleteMatcher, Self::Error> {
        let allocator = Allocator::default();
        let flags_text = flags.to_source_string();
        let parsed = LiteralParser::new(&allocator, source, Some(&flags_text), Options::default())
            .parse()
            .expect("a constructed pattern parses again");
        Ok(CompleteMatcher::lower(&parsed, source, names, flags))
    }
}

/// The finder of the required literal's bytes, when every unit is ASCII and the program does not
/// find the literal first: a program that starts every ASCII search at its prefix finds the same
/// literal there, so the run's own search answers a subject without it; an anchored one tries a
/// single position, which costs less than scanning the subject for the literal.
fn required_finder(
    required_literal: &[u32],
    backtracking: &backtrack::Program,
) -> Option<LiteralFinder> {
    (!required_literal.is_empty()
        && required_literal
            .iter()
            .all(|unit| *unit <= u32::from(ASCII_MAX)))
    .then(|| {
        required_literal
            .iter()
            .map(|unit| *unit as u8)
            .collect::<Vec<_>>()
    })
    .filter(|bytes| !(backtracking.searches_prefix(bytes) || backtracking.anchored_at_start()))
    .map(|bytes| literal_finder(&bytes))
}

impl std::fmt::Debug for Regex {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Regex")
            .field("capture_names", &self.capture_names)
            .field("has_named_groups", &self.has_named_groups)
            .finish_non_exhaustive()
    }
}

include!(concat!(env!("OUT_DIR"), "/canonical_preimages.rs"));

#[cfg(test)]
#[path = "lib/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "lib/canonical_preimage_tests.rs"]
mod canonical_preimage_tests;

mod keycap;

use keycap::keycap_sequence_widths;
