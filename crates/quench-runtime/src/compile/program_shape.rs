//! What a compilation expects its parsed program to be, and the eval context it compiles in.
use oxc_span::Span;

use crate::bytecode::Atom;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct EvalContext {
    pub in_function: bool,
    pub home_atom: Option<Atom>,
    pub super_calls: bool,
    pub class_initializer: bool,
}

/// What a compilation expects its parsed program to be.
#[derive(Clone, Copy)]
pub(super) enum ParsedProgramShape<'a> {
    Any,
    /// A classic host script run from its kept form, which records the room its first-call
    /// chunks append in (`ResidualProgram::kept_chunk_room`): as `Any`, and its functions and
    /// arrows compile on first call (`stubbing`), as an eval's do: its chunks append to the
    /// program it runs (`ResidualProgram::restore_chunk_room`), so calls into them stay within
    /// one program.
    FirstCallScript,
    /// A script whose functions keep their records: a host script whose program keeps only
    /// part of its compiled text (a static body), from which they cannot compile again, or an
    /// application's entry, whose own functions mostly run.
    KeptRecords,
    /// A Function-constructor program: its root function and the functions nested in its body.
    /// Each nested function and arrow compiles as a stub, as a script's do, but its captures are
    /// the body's bindings (`nested` stubs), not the global environment. Not replayable
    /// (`FirstCallScopes`), so its root functions stay empty (`first_call_roots`).
    ///
    /// `eager` compiles every body at load, as a native image must: a stub needs a compiler the
    /// image does not carry.
    DynamicFunction {
        parameter_list_end: usize,
        eager: bool,
    },
    Eval(EvalContext, Option<Span>),
    /// The chunk of a first-call stub: a Script of one function of a program's
    /// text, compiled as it is called, whole.
    ///
    /// A first-call chunk's functions and arrows compile on their own first calls too, against
    /// the chunk's scopes: a chunk that compiled them eagerly compiled a stubbed root's whole
    /// subtree at its first call, so a bundle's module wrapper, which runs once, compiled every
    /// function of its module (babylonjs-startup: about 9,000 that never run).
    FirstCallChunk(super::first_call::ChunkWindow<'a>),
}

impl ParsedProgramShape<'_> {
    /// Whether the load checked the function a first-call chunk compiles (`ChunkWindow::checked`):
    /// its early errors were found then, so the chunk's semantic analysis need not check them again.
    pub(super) fn checked_at_load(self) -> bool {
        matches!(self, Self::FirstCallChunk(window) if window.checked())
    }

    /// Whether each function compiles again from its own text alone: a script's or module's,
    /// or an eval's that its caller gives no context (indirect or global: unwrapped, a script).
    pub(super) fn replayable(
        self,
        private_names: &[(String, String)],
        annex_b_forbidden: &[String],
    ) -> bool {
        matches!(self, Self::Any | Self::FirstCallScript)
            || matches!(self, Self::Eval(context, None) if context == EvalContext::default()
            && private_names.is_empty() && annex_b_forbidden.is_empty())
    }

    /// Which functions and arrows of a source of this shape compile on first call (`first_call`).
    /// Every source shape that has a compiler at run time stubs them, at any size: a classic
    /// script, a module's or script's first-call form, an eval (replayable or not), and a
    /// Function-constructor program built lazily. A native image's Function-constructor program
    /// is eager (`DynamicFunction { eager: true }`): the image carries no compiler. A script
    /// (a CommonJS module included) loads far more functions than it calls, as engines' lazy
    /// parsing assumes; measured on npm packages, first-call compile cuts cold startup by up to
    /// 45% at unchanged throughput.
    pub(super) fn stubbing(self) -> Stubbing {
        let stubs = matches!(
            self,
            Self::FirstCallChunk(_)
                | Self::FirstCallScript
                | Self::Eval(..)
                | Self::DynamicFunction { eager: false, .. }
        );
        Stubbing {
            functions: stubs,
            arrows: stubs,
            skim: stubs,
        }
    }

    /// Where in the source lazily parsed bodies begin (`lazy_bodies::parse`): past a chunk's
    /// own function, past a Function-constructor program's root function, inside the method an
    /// eval in a method's context is wrapped in (whose body is the eval's code), else from the start.
    pub(super) fn lazy_from(self) -> u32 {
        match self {
            Self::FirstCallChunk(window) => window.lazy_from(),
            Self::DynamicFunction { .. } => DYNAMIC_FUNCTION_ROOT_START + 1,
            Self::Eval(_, Some(body)) => body.start,
            _ => 0,
        }
    }

    /// Whether function bodies of a source of this shape parse lazily (`lazy_bodies`): each
    /// compiles again from its own text (`replayable`), or compiles on first call.
    pub(super) fn lazy_functions(self, replayable: bool) -> bool {
        replayable || self.stubbing().functions
    }
}

/// Where a Function-constructor program's root function starts: its source is the expression
/// `(function anonymous(…`, so past the `(` (`DynamicFunctionSource::new`). A lazy body's function
/// at or past `lazy_from` parses lazily, so the root's own body stays eager.
const DYNAMIC_FUNCTION_ROOT_START: u32 = 1;

/// Which functions of a source compile on first call.
#[derive(Clone, Copy)]
pub(super) struct Stubbing {
    pub(super) functions: bool,
    /// Arrow functions compile on first call too, so the skim may take their bodies
    /// (`BodyFacts::skim`); otherwise they parse whole.
    pub(super) arrows: bool,
    /// The lazily parsed bodies are skimmed where the skim takes them (`BodyFacts::skim`), a
    /// body it declines parsing whole. A stubbed program's declined bodies parse whole and are
    /// checked (a script) or left unchecked (an eval, whose chunks check their own text).
    pub(super) skim: bool,
}
