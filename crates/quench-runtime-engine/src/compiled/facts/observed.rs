use super::*;

/// The registers `instruction` leaves unless they hold Numbers (what its transfer proves of
/// operands it does not write): a loop that does not write one may have that proved once, on its
/// entering edge, instead of by each use.
pub(crate) fn proves_numbers(
    instruction: WideInstruction,
    registers: usize,
    constants: &[Constant],
    written: &dyn Fn(WideInstruction) -> Writes,
    native_calls: bool,
) -> Vec<Register> {
    let mut types = vec![Type::ANY; registers];
    let operation = Operation::<u64, ()>::of(instruction);
    if matches!(
        transfer(
            &mut types,
            instruction,
            operation.as_ref(),
            constants,
            written,
            native_calls
        ),
        Flow::Leaves
    ) {
        return Vec::new();
    }
    let written = written(instruction);
    (0..registers)
        .filter(|register| {
            types[*register].is_subtype(Type::NUMBER) && !written.contains(&(*register as Register))
        })
        .map(|register| register as Register)
        .collect()
}

/// An element read the entry observed to hold Numbers or int32s: its unit PC and the type its
/// result is proved to have, where it leaves for any other element.
#[derive(Clone, Copy)]
pub(crate) struct ObservedRead {
    pub(crate) pc: usize,
    pub(crate) ty: Type,
    /// The typed array kind the interpreter's element record at `pc` was switched to (`requicken_typed`):
    /// the access proves its view for that kind alone (`Observed::kind_at`). A write's entry types nothing (`Type::ANY`).
    pub(crate) kind: Option<quench_runtime::tier_surface::TypedArrayKind>,
}

/// The element reads an entry observed to yield Numbers or int32s (sorted by PC).
#[derive(Clone, Copy)]
pub(crate) struct Observed<'a>(pub(crate) &'a [ObservedRead]);

impl Observed<'_> {
    pub(crate) const NONE: Observed<'static> = Observed(&[]);

    /// The type the element read at `pc` was observed to yield.
    pub(crate) fn at(&self, pc: usize) -> Option<Type> {
        self.0
            .binary_search_by_key(&pc, |read| read.pc)
            .ok()
            .map(|at| self.0[at].ty)
            .filter(|ty| *ty != Type::ANY)
    }

    /// The typed array kind the element access at `pc` was observed to take (`ObservedRead::kind`).
    pub(crate) fn kind_at(
        &self,
        pc: usize,
    ) -> Option<quench_runtime::tier_surface::TypedArrayKind> {
        self.0
            .binary_search_by_key(&pc, |read| read.pc)
            .ok()
            .and_then(|at| self.0[at].kind)
    }
}

/// `transfer`, where an element read observed to hold Numbers or int32s (`Facts::observed`)
/// defines that type.
pub(super) fn transfer_observed(
    types: &mut [Type],
    instruction: WideInstruction,
    constants: &[Constant],
    written: &dyn Fn(WideInstruction) -> Writes,
    native_calls: bool,
    observed: Option<Type>,
) -> Flow {
    // The instruction decodes once: its unary and general transfers both read this operation.
    let operation = Operation::<u64, ()>::of(instruction);
    let flow = unary_transfer(types, instruction, operation.as_ref()).unwrap_or_else(|| {
        transfer(
            types,
            instruction,
            operation.as_ref(),
            constants,
            written,
            native_calls,
        )
    });
    // `observed` names only the reads the observation typed (element reads, `length` reads).
    if let Some(ty) = observed {
        for register in written(instruction) {
            set(types, register, ty);
        }
    }
    flow
}

/// Prove a checked integer entry contract by induction. Every native write
/// and every backedge must preserve the entry hypothesis. Rejecting one input
/// removes that assumption from all dependent proofs on the next iteration.
#[allow(clippy::too_many_arguments)]
pub(crate) fn inductive_int32(
    initial: &mut [Type],
    candidates: quench_runtime::dataflow::BitSet,
    body: std::ops::RangeInclusive<usize>,
    instructions: &[WideInstruction],
    leaders: &quench_runtime::dataflow::BitSet,
    constants: &[Constant],
    written: &dyn Fn(WideInstruction) -> Writes,
    own_shape: &dyn Fn(usize) -> Option<(Register, u32)>,
    native_calls: bool,
    raises: &[Raise],
    observed: Observed<'_>,
) -> Option<Facts> {
    inductive(
        initial,
        candidates,
        Type::INT32,
        body,
        instructions,
        leaders,
        constants,
        written,
        own_shape,
        native_calls,
        raises,
        observed,
    )
}
