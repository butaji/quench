//! The derived-fact bits a function packs and the fact tables a program answers from.

#[allow(unused_imports)]
use super::*;

/// The records of the implicit `constructor(...args) { super(...args); }` that
/// `Function::super_forwarding` reads: the rest list, the parent's four, the construction,
/// the receiver binding and the return.
pub(super) const FORWARDED_REST_RECORDS: usize = 8;
/// The records of `constructor(a, b) { super(a, b); }` besides its parameter loads: the
/// parent's four and a spare `undefined` load, then the construction, its check, the
/// receiver binding, an `undefined` load and the return.
pub(super) const FORWARDED_PARAMETERS_FRAME: usize = 10;
/// The records a forwarding constructor may add to its shape: the rewrite's copy of the
/// active function into the parent call's window, a `Move` right before the call.
pub(super) const FORWARDED_WINDOW_COPY: usize = 1;

/// Call-setup facts derived once per function from its static layout, so an activation reads
/// one cached word instead of re-testing each flag.
/// What a constructor that only constructs its parent passes on
/// (`Function::super_forwarding`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuperForwarded {
    /// Every value it was passed.
    Passed,
    /// Its parameters, those not passed `undefined`.
    Parameters(u16),
}

/// How an activation keeps its `arguments` binding as the values it was passed
/// (`Function::kept_arguments`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptArguments {
    /// Every read answers from the values or forwards them, as an unmaterialized binding.
    Forwards,
    /// Such reads, then a read that makes the object, which no read of the binding follows.
    Passes,
}

/// The facts before the call plan in `Function::derived_facts`' packing, by bit position.
#[derive(Clone, Copy)] // AUDIT(TOD-2540 #19) open work order (do it, then delete this comment; never delete it unfixed): Delete this enum and its bit() by using LazyFlag, the one fact enum, for the packed derived_facts bits.
pub(crate) enum DerivedFact {
    ActivationBindings,
    LiveParameters,
    StaticNameScope,
    DynamicScopeAccess,
}

impl DerivedFact {
    #[inline]
    pub(crate) const fn bit(self) -> u32 {
        1 << self as u32
    }
}

pub(super) const DERIVED_FACT_COUNT: u32 = DerivedFact::DynamicScopeAccess as u32 + 1;

/// The tables a function's derived facts read beyond its record (`Function::derived_facts`):
/// its program's atom names, the kinds of the functions it makes and the superinstructions.
/// A finished program answers them, and so does its compiler while it loads once the
/// function and every function nested in it are finished (`Compiler::finish_early`).
pub(crate) trait FactTables {
    /// The atom's text, or `None` for an id outside the table.
    fn atom_name(&self, atom: usize) -> Option<&str>;
    /// Whether function `function` is an arrow, or `None` for an id outside the table.
    fn function_is_arrow(&self, function: usize) -> Option<bool>;
    fn superinstructions(&self) -> &[Superinstruction];
}

impl FactTables for ResidualProgram {
    fn atom_name(&self, atom: usize) -> Option<&str> {
        self.atoms.get(atom)
    }

    fn function_is_arrow(&self, function: usize) -> Option<bool> {
        self.functions
            .get(function)
            .map(|slot| slot.header().is_arrow)
    }

    fn superinstructions(&self) -> &[Superinstruction] {
        &self.superinstructions
    }
}

impl ResidualProgram {
    /// The dynamic code this program runs, which only an engine compiles at run time: a direct
    /// `eval` or a `with` statement (a function whose names do not resolve statically), or a read
    /// of the global `eval` or `Function` (indirect eval, `new Function`). `None` where it runs none.
    pub fn dynamic_code(&self) -> Option<&'static str> {
        (0..self.function_count()).find_map(|index| {
            let function = self.function(index);
            if !function.own_names_resolve_statically(self) {
                return Some("a direct eval or a with statement");
            }
            function
                .instructions()
                .filter(|instruction| instruction.op().loads_name())
                .find_map(|instruction| match self.atom_name(instruction.atom_index() as usize) {
                    Some("eval") => Some("eval"),
                    Some("Function") => Some("the Function constructor"),
                    _ => None,
                })
        })
    }
}
