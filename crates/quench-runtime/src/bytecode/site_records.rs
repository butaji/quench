//! Method, object, literal, and field sites; handlers; and the program kind.

#[allow(unused_imports)]
use super::*;

#[derive(Clone, Copy, Debug)]
pub struct MethodSite {
    pub atom: Atom,
    pub cache: u16,
    pub argument_start: u32,
    pub argument_count: u16,
    pub receiver_path: ReceiverPath,
}

impl MethodSite {
    /// A site whose receiver is its own register (no receiver path): `atom` read through `cache`,
    /// with `argument_count` arguments from `argument_start` of the call's window.
    pub const fn plain(atom: Atom, cache: u16, argument_start: u32, argument_count: u16) -> Self {
        Self {
            atom,
            cache,
            argument_start,
            argument_count,
            receiver_path: ReceiverPath::NONE,
        }
    }
}

const _: () = assert!(size_of::<MethodSite>() == 20);

/// The prototype a literal site's objects are made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiteralPrototype {
    /// The realm's `Object.prototype`.
    Object,
    /// None: a literal led by `__proto__: null`.
    Null,
}

impl LiteralPrototype {
    /// The prototype an encoded record's flag names: set for `Null`.
    pub(crate) fn from_null(null: bool) -> Self {
        if null { Self::Null } else { Self::Object }
    }

    pub(crate) fn is_null(self) -> bool {
        self == Self::Null
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ObjectSite {
    pub atoms: SmallVec<[Atom; INLINE_OBJECT_SITE_ATOMS]>,
    pub prototype: LiteralPrototype,
}

/// One step of a nested literal of constants (`MakeLiteralTemplate`), run in order over a
/// stack of values: a constant pushes its value, and an array or an object replaces the
/// element or property values on top of the stack with a fresh container of them. A
/// template's steps leave exactly one value, the literal.
#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiteralStep {
    Constant(u32),
    /// A Number that is an int32 (`Value::integer`), held in the step: the elements of a
    /// bundle's data tables (text-encoding indexes: about 80K in JetStream web-ssr's) then
    /// neither enter nor search the constant table.
    Int(i32),
    /// An array of the given number of elements.
    Array(u32),
    /// An object of an object site's keys, one value each.
    Object(u32),
    /// The value of the JSON text at this byte of the program's source: a data script's
    /// literal (`compile::data_literal`), which the source holds in place of its tree.
    Json(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RegExpLiteralSite {
    pub pattern_constant: u32,
    pub flags_constant: u32,
    /// The literal's only use is as the receiver of a `test` or `exec` call (`/re/.test(s)`):
    /// while those builtins are intact the object never escapes, so one object per site
    /// serves every evaluation (`Vm::regexp_literal_of`).
    pub receiver: bool,
}

/// A fused window of narrow instructions, held once in the expanded form dispatch reads (every
/// operand of every part). Its parts are never wide references, which `new` checks. The packed
/// form of the same parts was a second copy of them, and nothing reads it.
#[derive(Clone, Copy, Debug)]
pub struct Superinstruction {
    pub wide: [WideInstruction; 4],
}

impl Superinstruction {
    pub(crate) fn new(code: [Instr; 4]) -> Self {
        assert!(
            code.iter().all(|part| !part.is_wide()),
            "a superinstruction's parts are narrow"
        );
        Self {
            wide: code.map(Instr::as_wide),
        }
    }
}

/// Where a handler stores the value thrown to it: a frame local, or the register late
/// frame-register promotion moved that local into (`compile::frame_registers`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThrownValueSlot {
    Local(u16),
    Register(Register),
}

#[derive(Clone, Copy, Debug)]
pub struct Handler {
    pub start: u32,
    pub end: u32,
    pub target: u32,
    pub slot: Option<ThrownValueSlot>,
    pub return_target: Option<u32>,
    pub return_slot: Option<u16>,
    pub with_depth: u16,
}

/// The argument count of a forwarding `apply` call: the receiver and `arguments`.
pub const FORWARDED_APPLY_ARGUMENTS: u16 = 2;

/// The record index of a `ForwardedThisMethod` body's forwarding call: after the reads of
/// the method and `apply` and the loads of `this` and `arguments`.
pub(crate) const FORWARDED_THIS_METHOD_CALL: u32 = 4;

/// A constructor body that forwards its construction to a method of `this`
/// (`Function::forwarded_this_method`): the atom and cache site of each read, and the
/// forwarding call's record index and result register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForwardedThisMethod {
    pub method: (Atom, u16),
    pub apply: (Atom, u16),
    pub call_pc: u32,
    pub call_result: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldPart {
    First,
    Second,
    Sink,
}

#[derive(Clone, Copy, Debug)]
pub struct FieldSite {
    pub base: FieldBase,
    pub first: (Atom, u16),
    pub second: Option<(Atom, u16)>,
    pub sink: Option<(Atom, u16)>,
    /// The compiled-source offsets the site's parts come from, each a `source_word`.
    pub(crate) sources: [u32; 3],
}
impl FieldSite {
    /// The `sources` word of a part with no compiled-source offset. It is never an offset: a
    /// source of `u32::MAX` bytes cannot be named (`source_word`).
    pub(crate) const NO_SOURCE: u32 = u32::MAX;

    /// `offset` as a `sources` word.
    pub(crate) const fn source_word(offset: Option<u32>) -> u32 {
        match offset {
            Some(offset) if offset != Self::NO_SOURCE => offset,
            _ => Self::NO_SOURCE,
        }
    }

    pub(crate) fn source_offsets(self) -> [Option<u32>; 3] {
        self.sources
            .map(|word| (word != Self::NO_SOURCE).then_some(word))
    }

    pub(crate) fn source(self, part: FieldPart) -> Option<u32> {
        self.source_offsets()[part as usize]
    }

    /// The part whose read comes last (the second field's where it has one): the read whose
    /// getter a call from the site's record makes (`Vm::resolve_field`).
    pub(crate) fn last_read_part(self) -> FieldPart {
        if self.second.is_some() {
            FieldPart::Second
        } else {
            FieldPart::First
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramKind {
    Script,
    Module,
    Eval,
    Wasm,
}

binary_tags!(ProgramKind { Script = 0, Module = 1, Eval = 2, Wasm = 3 });
