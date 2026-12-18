//! The packed function header and the function slot a program stores per record.

use super::*;
use quench_stack::lazy::Lazy;

impl PackedHeader {
    /// The kind's code (`FunctionKind::code`) in the low four bits.
    pub(super) const KIND_MASK: u8 = 0b1111;
    pub(super) const PROTOTYPE_UNOBSERVABLE: u8 = 1 << 4;
    pub(super) const INHERITED_WITH_SCOPE: u8 = 1 << 5;

    #[inline]
    pub(super) fn word(value: Option<u32>) -> u32 {
        let word = value.unwrap_or(NO_WORD);
        assert!(
            value.is_none() || word != NO_WORD,
            "a header word reaches u32::MAX"
        );
        word
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn option(word: u32) -> Option<u32> {
        (word != NO_WORD).then_some(word)
    }

    pub(super) fn pack(header: &FunctionHeader) -> Self {
        let flag = |on: bool, bit: u8| if on { bit } else { 0 };
        let (span_start, span_end) = match header.source_span {
            Some(span) => (Self::word(Some(span.start)), span.end),
            None => (NO_WORD, 0),
        };
        Self {
            parent: Self::word(header.parent),
            name: Self::word(header.name.map(Atom::raw)),
            inferred_name: Self::word(header.inferred_name.map(Atom::raw)),
            span_start,
            span_end,
            length: header.length,
            dispatch: header.dispatch,
            flags: header.kind.code()
                | flag(header.prototype_unobservable, Self::PROTOTYPE_UNOBSERVABLE)
                | flag(header.inherited_with_scope, Self::INHERITED_WITH_SCOPE),
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn unpack(self) -> FunctionHeader {
        let flag = |bit: u8| self.flags & bit != 0;
        FunctionHeader {
            kind: FunctionKind::from_code(self.flags & Self::KIND_MASK)
                .expect("a packed header holds a kind code"),
            parent: Self::option(self.parent),
            name: Self::option(self.name).map(Atom::from_raw),
            inferred_name: Self::option(self.inferred_name).map(Atom::from_raw),
            source_span: Self::option(self.span_start).map(|start| SourceSpan {
                start,
                end: self.span_end,
            }),
            length: self.length,
            dispatch: self.dispatch,
            prototype_unobservable: flag(Self::PROTOTYPE_UNOBSERVABLE),
            inherited_with_scope: flag(Self::INHERITED_WITH_SCOPE),
        }
    }
}

/// What a record built from its program (`ResidualProgram::built_record`) is for: kept as the
/// function's record, which its first call makes, or read once and dropped.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RecordUse {
    Kept,
    Transient,
}

/// One entry of a program's function table: the header, always present, and the compiled
/// record, written once. Reading the record through `Deref` requires that it was compiled.
/// Clones of a program share its records (installing an entry clones it into the VM); a
/// change through `DerefMut` copies a shared record first.
///
/// A slot is in one of three states: compiled (`record` set); unlowered, holding the record
/// its load finished but for the lowering its first read completes (`compile::lower_settled`);
/// or released, its first read compiling the record again from source or decoding it.
#[derive(Clone, Debug)]
pub struct FunctionSlot {
    pub(super) header: PackedHeader,
    pub(super) record: std::cell::OnceCell<std::rc::Rc<Function>>,
    pub(super) unlowered: UnlowerCell,
    /// The unlowered record its first runs execute until it lowers (`tier0`).
    pub(super) tier0: Lazy<tier0::Tier0Block>,
    /// The code a first-call stub's first call compiled, once it did (`Vm::compile_first_chunk`),
    /// packed as `(program + 1) << 32 | function`, 0 while there is none. Calls of every closure
    /// of the stub enter it.
    pub(super) compiled: std::cell::Cell<u64>,
}

/// A slot's unlowered record: as compiled, for a function about to run (a first-call chunk's),
/// or packed (`binary::pack_unlowered`) for one a whole load left unread, which most such
/// functions stay (a 3.4 MB bundle: 12K functions, 2K ever called).
#[derive(Clone, Debug)]
pub(super) enum Unlowered {
    Record(std::rc::Rc<Function>),
    Packed(Box<binary::PackedUnlowered>),
    /// A first-call stub's: the record its program's stubs of one kind share, with the parts
    /// that are the stub's own (`StubRecord`).
    Template(Box<StubRecord>),
}

/// A first-call stub's unlowered record: the record its program's stubs of one kind share, and
/// what the slot's header and these parts make its own (`FunctionHeader::own`).
#[derive(Clone, Debug)]
pub(super) struct StubRecord {
    pub(super) template: std::rc::Rc<Function>,
    /// The stub's own name bindings, which share its scopes.
    pub(super) name_bindings: NameBindings,
    /// The stub's own captures of its parent's declarations (`capture_layout::inputs`): a
    /// declaration's stub captures the slot that declares it, which differs per stub.
    pub(super) declared_captures: crate::heap::ThinBoxSlice<u16>,
}

impl StubRecord {
    fn of(function: &Function, template: std::rc::Rc<Function>) -> Self {
        Self {
            template,
            name_bindings: function.name_bindings.clone(),
            declared_captures: function.declared_captures.clone(),
        }
    }
}

impl Unlowered {
    #[inline]
    pub(super) fn function(&self, header: FunctionHeader) -> Function {
        match self {
            Self::Record(function) => Function::clone(function),
            Self::Packed(packed) => binary::unpack_unlowered(packed, &header),
            Self::Template(stub) => header.own(StubRecord::clone(stub)),
        }
    }

    #[inline]
    pub(super) fn into_function(self, header: FunctionHeader) -> Function {
        match self {
            Self::Record(function) => std::rc::Rc::unwrap_or_clone(function),
            Self::Packed(packed) => binary::unpack_unlowered(&packed, &header),
            Self::Template(stub) => header.own(*stub),
        }
    }
}

/// A slot's `Unlowered`, held in a `Cell` so that a slot shared by its program is changed through
/// `&self` without a borrow flag: `with` takes the record out for the read and puts it back.
pub(super) struct UnlowerCell(pub(super) std::cell::Cell<Option<Unlowered>>);

impl UnlowerCell {
    #[inline]
    pub(super) fn new(unlowered: Option<Unlowered>) -> Self {
        Self(std::cell::Cell::new(unlowered))
    }

    /// `read` over the record, which stays in the slot.
    #[inline]
    pub(super) fn with<R>(&self, read: impl FnOnce(Option<&Unlowered>) -> R) -> R {
        let unlowered = self.0.take();
        let result = read(unlowered.as_ref());
        self.0.set(unlowered);
        result
    }

    #[inline]
    pub(super) fn set(&self, unlowered: Option<Unlowered>) {
        self.0.set(unlowered);
    }

    #[inline]
    pub(super) fn take(&self) -> Option<Unlowered> {
        self.0.take()
    }
}

impl Clone for UnlowerCell {
    fn clone(&self) -> Self {
        Self::new(self.with(|unlowered| unlowered.cloned()))
    }
}

impl std::fmt::Debug for UnlowerCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.with(|unlowered| std::fmt::Debug::fmt(&unlowered, f))
    }
}

impl FunctionSlot {
    pub(super) fn new(
        header: FunctionHeader,
        record: Option<Function>,
        unlowered: Option<Unlowered>,
    ) -> Self {
        let record = record.map_or_else(Default::default, |function| {
            std::rc::Rc::new(function).into()
        });
        Self {
            header: PackedHeader::pack(&header),
            record,
            unlowered: UnlowerCell::new(unlowered),
            tier0: Lazy::default(),
            compiled: Default::default(),
        }
    }

    /// The code this stub's first call compiled, which calls of the stub enter instead.
    #[inline]
    pub(crate) fn compiled_code(&self) -> Option<(crate::vm::ProgramId, u32)> {
        match self.compiled.get() {
            0 => None,
            packed => Some((
                crate::vm::ProgramId::from_raw((packed >> 32) as u32 - 1),
                packed as u32,
            )),
        }
    }

    /// Records `code` as this stub's compiled code, which it is given once.
    pub(crate) fn set_compiled_code(&self, (program, function): (crate::vm::ProgramId, u32)) {
        debug_assert_eq!(self.compiled.get(), 0, "a stub compiles once");
        self.compiled
            .set((u64::from(program.raw()) + 1) << 32 | u64::from(function));
    }

    #[inline]
    pub(crate) fn compiled(function: Function) -> Self {
        Self::new(FunctionHeader::of(&function), Some(function), None)
    }

    /// A function whose record its program compiles again on the function's first read.
    #[inline]
    pub(crate) fn released(header: FunctionHeader) -> Self {
        Self::new(header, None, None)
    }

    /// A function whose load settled its dispatch class, the header's last fact, and left
    /// the rest of its lowering to its first read.
    #[inline]
    pub(crate) fn unlowered(function: Function) -> Self {
        Self::new(
            FunctionHeader::of(&function),
            None,
            Some(Unlowered::Record(std::rc::Rc::new(function))),
        )
    }

    /// An unlowered function its load leaves unread: its record kept packed until its first read.
    #[inline]
    pub(crate) fn unlowered_packed(function: Function) -> Self {
        Self::new(
            FunctionHeader::of(&function),
            None,
            Some(Unlowered::Packed(binary::pack_unlowered(&function))),
        )
    }

    /// A first-call stub's slot: `function`'s header over `template`, the record of its kind,
    /// unlowered and shared with its program's other stubs of that kind.
    pub(crate) fn unlowered_template(function: &Function, template: std::rc::Rc<Function>) -> Self {
        let stub = StubRecord::of(function, template);
        debug_assert!(
            binary::packs_alike(&FunctionHeader::of(function).own(stub.clone()), function),
            "a stub's record is its template's under its own header",
        );
        Self::new(
            FunctionHeader::of(function),
            None,
            Some(Unlowered::Template(Box::new(stub))),
        )
    }

    /// Whether the slot holds no record, compiled or unlowered: its first read compiles
    /// the record again or decodes it.
    #[cfg(test)]
    pub(crate) fn is_released(&self) -> bool {
        self.record.get().is_none()
            && self.unlowered.with(|held| held.is_none())
            && self.tier0.peek().is_none()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn header(&self) -> FunctionHeader {
        self.header.unpack()
    }

    /// The compiled record, when it exists: the lowered one, else the one its first runs
    /// execute unlowered (`tier0`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn record(&self) -> Option<&Function> {
        self.record
            .get()
            .map(|function| &**function)
            .or_else(|| self.tier0.peek().map(|tier0| tier0.record()))
    }

    /// Drops the record, which its program compiles again on the function's next read.
    #[inline]
    pub(super) fn release(&mut self) {
        self.record.take();
        self.unlowered.take();
        self.tier0.release(());
    }
}

impl std::ops::Deref for FunctionSlot {
    type Target = Function;

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn deref(&self) -> &Function {
        self.record()
            .expect("a function's record is read only once it is compiled")
    }
}

impl std::ops::DerefMut for FunctionSlot {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn deref_mut(&mut self) -> &mut Function {
        // A change to a record still running unlowered makes it the compiled one.
        self.settle_tier0();
        std::rc::Rc::make_mut(
            self.record
                .get_mut()
                .expect("a function's record is changed only once it is compiled"),
        )
    }
}

impl From<Function> for FunctionSlot {
    fn from(function: Function) -> Self {
        Self::compiled(function)
    }
}
