use super::*;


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

