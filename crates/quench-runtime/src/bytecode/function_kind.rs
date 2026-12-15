//! The kind of a function: how its body runs and how it may be called. The parser or compiler
//! decides it once, where it classifies the function; every reader asks the methods below.

/// How a function's body runs: once, or as a coroutine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Body {
    #[default]
    Plain,
    Async,
    Generator,
    AsyncGenerator,
}

impl Body {
    /// The body of a function with the given `async` and `*` markers.
    pub const fn of(is_async: bool, is_generator: bool) -> Self {
        match (is_async, is_generator) {
            (false, false) => Self::Plain,
            (true, false) => Self::Async,
            (false, true) => Self::Generator,
            (true, true) => Self::AsyncGenerator,
        }
    }

    pub const fn is_async(self) -> bool {
        matches!(self, Self::Async | Self::AsyncGenerator)
    }

    pub const fn is_generator(self) -> bool {
        matches!(self, Self::Generator | Self::AsyncGenerator)
    }
}

/// Whether an arrow is lexically inside a class field initializer, whose `this` and `super` it
/// shares (its `arguments` and `new.target` bind nothing of its own).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Enclosure {
    #[default]
    Free,
    ClassInitializer,
}

impl Enclosure {
    /// `ClassInitializer` when `in_class_initializer` holds, else `Free`.
    pub const fn of(in_class_initializer: bool) -> Self {
        if in_class_initializer {
            Self::ClassInitializer
        } else {
            Self::Free
        }
    }
}

/// Whether a class constructor extends a superclass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heritage {
    Base,
    Derived,
}

/// What kind of function a compiled record is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FunctionKind {
    /// A function declaration or expression: constructible exactly when its body is plain.
    Ordinary(Body),
    /// An arrow function, never constructible. Its body is `Plain` or `Async`.
    Arrow(Body, Enclosure),
    /// An object or class method, getter or setter: never constructible.
    Method(Body),
    /// A class constructor.
    Constructor(Heritage),
    /// A class field initializer thunk: never constructible.
    ClassInitializer,
}

/// The kind of a record with no marks: a plain method, which is not constructible.
impl Default for FunctionKind {
    fn default() -> Self {
        Self::Method(Body::Plain)
    }
}

impl FunctionKind {
    /// The body this kind runs (a class constructor or initializer runs a plain body).
    pub const fn body(self) -> Body {
        match self {
            Self::Ordinary(body) | Self::Arrow(body, _) | Self::Method(body) => body,
            Self::Constructor(_) | Self::ClassInitializer => Body::Plain,
        }
    }

    pub const fn is_async(self) -> bool {
        self.body().is_async()
    }

    pub const fn is_generator(self) -> bool {
        self.body().is_generator()
    }

    pub const fn is_arrow(self) -> bool {
        matches!(self, Self::Arrow(..))
    }

    pub const fn constructible(self) -> bool {
        matches!(self, Self::Ordinary(Body::Plain) | Self::Constructor(_))
    }

    pub const fn is_class_constructor(self) -> bool {
        matches!(self, Self::Constructor(_))
    }

    pub const fn derived(self) -> bool {
        matches!(self, Self::Constructor(Heritage::Derived))
    }

    pub const fn class_initializer(self) -> bool {
        matches!(self, Self::ClassInitializer)
    }

    /// Whether this function is a class initializer or an arrow inside one.
    pub const fn in_class_initializer(self) -> bool {
        matches!(
            self,
            Self::ClassInitializer | Self::Arrow(_, Enclosure::ClassInitializer)
        )
    }
}

/// Whether a function's code is strict.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Strictness {
    #[default]
    Sloppy,
    Strict,
}

impl Strictness {
    /// `Strict` when `strict` holds, else `Sloppy`.
    pub const fn of(strict: bool) -> Self {
        if strict { Self::Strict } else { Self::Sloppy }
    }

    pub const fn is_strict(self) -> bool {
        matches!(self, Self::Strict)
    }
}

/// Every kind, in the order of its `code`.
const KINDS: [FunctionKind; 15] = [
    FunctionKind::Ordinary(Body::Plain),
    FunctionKind::Ordinary(Body::Async),
    FunctionKind::Ordinary(Body::Generator),
    FunctionKind::Ordinary(Body::AsyncGenerator),
    FunctionKind::Arrow(Body::Plain, Enclosure::Free),
    FunctionKind::Arrow(Body::Async, Enclosure::Free),
    FunctionKind::Arrow(Body::Plain, Enclosure::ClassInitializer),
    FunctionKind::Arrow(Body::Async, Enclosure::ClassInitializer),
    FunctionKind::Method(Body::Plain),
    FunctionKind::Method(Body::Async),
    FunctionKind::Method(Body::Generator),
    FunctionKind::Method(Body::AsyncGenerator),
    FunctionKind::Constructor(Heritage::Base),
    FunctionKind::Constructor(Heritage::Derived),
    FunctionKind::ClassInitializer,
];

/// The first code of the arrow kinds: one code per body and enclosure pair.
const ARROW_CODE_BASE: u8 = 4;
/// Codes an arrow's enclosure takes past the codes of its body.
const ENCLOSURE_CODE_STRIDE: u8 = 2;
/// The first code of the method kinds: one code per body.
const METHOD_CODE_BASE: u8 = 8;
/// The code of a base class constructor.
const BASE_CONSTRUCTOR_CODE: u8 = 12;
/// The code of a derived class constructor.
const DERIVED_CONSTRUCTOR_CODE: u8 = 13;
/// The code of a class field initializer thunk.
const CLASS_INITIALIZER_CODE: u8 = 14;

impl FunctionKind {
    /// This kind as a 4-bit code, for the packed function header (`from_code` reads it back).
    /// An arrow's code takes its body as `Plain` or `Async` only.
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::Ordinary(body) => body as u8,
            Self::Arrow(body, enclosure) => {
                ARROW_CODE_BASE + ENCLOSURE_CODE_STRIDE * (enclosure as u8) + body as u8
            }
            Self::Method(body) => METHOD_CODE_BASE + body as u8,
            Self::Constructor(Heritage::Base) => BASE_CONSTRUCTOR_CODE,
            Self::Constructor(Heritage::Derived) => DERIVED_CONSTRUCTOR_CODE,
            Self::ClassInitializer => CLASS_INITIALIZER_CODE,
        }
    }

    /// The kind `code` names, if any.
    pub(crate) fn from_code(code: u8) -> Option<Self> {
        KINDS.get(usize::from(code)).copied()
    }
}
