//! The Error classes a closed program constructs and throws, and the layout of their records. One definition, read by the
//! solve (`Made::Error`, the realm's error globals, `Thrown::ErrorRecord`), by the storage that lays the records out
//! (`closed::Storage`), and by the support object's `describe` (`aot::unwind`, which includes this file by path). It
//! imports nothing, so the support object compiles it alone.

/// The Error classes. A class's discriminant is its class word: the first word of each record of the class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ErrorClass {
    Error = 0,
    TypeError = 1,
    RangeError = 2,
    ReferenceError = 3,
}

/// Each class's name, one definition shared by `name` and `named`.
const ERROR_NAME: &str = "Error";
const TYPE_ERROR_NAME: &str = "TypeError";
const RANGE_ERROR_NAME: &str = "RangeError";
const REFERENCE_ERROR_NAME: &str = "ReferenceError";

impl ErrorClass {
    /// Every class, in class-word order.
    pub const ALL: [ErrorClass; 4] = [
        Self::Error,
        Self::TypeError,
        Self::RangeError,
        Self::ReferenceError,
    ];

    /// The class's name: its constructor's global name, and the name an uncaught throw prints.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Error => ERROR_NAME,
            Self::TypeError => TYPE_ERROR_NAME,
            Self::RangeError => RANGE_ERROR_NAME,
            Self::ReferenceError => REFERENCE_ERROR_NAME,
        }
    }

    /// The class word a record of this class holds.
    pub const fn word(self) -> usize {
        self as usize
    }

    /// The class a class word names, where one does.
    pub fn of_word(word: usize) -> Option<Self> {
        Self::ALL.get(word).copied()
    }

    /// The class whose constructor is the global `name`, where one is.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            ERROR_NAME => Some(Self::Error),
            TYPE_ERROR_NAME => Some(Self::TypeError),
            RANGE_ERROR_NAME => Some(Self::RangeError),
            REFERENCE_ERROR_NAME => Some(Self::ReferenceError),
            _ => None,
        }
    }
}

/// The word of an error record that holds its class.
pub const CLASS_WORD: usize = 0;
/// The word of an error record that holds its message: the string value the construction passed, which `describe`
/// reads as text (`string_text`).
pub const MESSAGE_WORD: usize = 1;
/// The words of an error record: its class word, then its message word.
pub const RECORD_WORDS: usize = 2;

/// A set of Error classes, as a bitset over class words (bit `word` for each class).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ErrorClasses(u8);

impl ErrorClasses {
    /// The set holding `class`.
    pub fn of(class: ErrorClass) -> Self {
        Self(1 << class.word())
    }

    /// This set with `class` added.
    pub fn with(self, class: ErrorClass) -> Self {
        Self(self.0 | Self::of(class).0)
    }

    /// Whether `class` is in the set.
    pub fn contains(self, class: ErrorClass) -> bool {
        self.0 & Self::of(class).0 != 0
    }

    /// The classes in the set, in class-word order.
    pub fn classes(self) -> impl Iterator<Item = ErrorClass> {
        ErrorClass::ALL
            .into_iter()
            .filter(move |&class| self.contains(class))
    }
}
