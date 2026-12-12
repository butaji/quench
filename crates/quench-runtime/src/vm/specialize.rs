//! Futamura's projections over Quench's one interpreter.
//!
//! The interpreter is the shared semantic operations: one per opcode, reached
//! through `Vm::resolve_step_operation`. A residual program is the static
//! input. A [`Specializer`] is the first projection: it residualizes the
//! interpreter for one program, folding exactly the inputs its [`Division`]
//! names as known (Ershov's mixed computation). A generating extension is the
//! second projection's unit: from one instruction's static inputs it produces
//! that instruction's residual code, so applying it across a program is a
//! compiler derived from the interpreter. Rust monomorphization produces the
//! per-opcode semantic entries at build time, and copy-and-patch stencils
//! compile the residual shapes once per process.
//!
//! The contract, the division table and the plan live in
//! `Linear TOD-1232`.

#[cfg(test)]
mod tests {
    use crate::typed_ir::BindingTime;
    use crate::typed_ir::Division;

    #[test]
    fn stable_facts_fold_unless_offline_and_sites_fold_only_online() {
        assert!(Division::Online.folds(BindingTime::Stable));
        assert!(
            Division::Frozen.folds(BindingTime::Stable),
            "a frozen image folds whole-program Stable facts"
        );
        assert!(
            !Division::Offline.folds(BindingTime::Stable),
            "an unfrozen AOT image takes no dependency on heap state"
        );
        assert!(
            !Division::Frozen.folds(BindingTime::Site),
            "a frozen image has no feedback sites"
        );
        assert!(Division::Online.folds(BindingTime::Site));
    }
}
