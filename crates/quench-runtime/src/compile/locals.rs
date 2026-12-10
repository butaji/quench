use super::*;
use rustc_hash::FxHashSet;

impl Compiler<'_> {
    pub(super) fn collect_locals(
        &mut self,
        body: &[Statement<'_>],
        output: &mut Vec<Atom>,
        strict: bool,
        implicit_arguments_binding: bool,
        annex_b_collisions: &early::AnnexBCollisions,
    ) -> FxHashSet<Atom> {
        let mut seen: FxHashSet<_> = output.iter().copied().collect();
        let mut function_scope = seen.clone();
        self.collect_locals_into(
            body,
            output,
            &mut seen,
            &mut function_scope,
            strict,
            implicit_arguments_binding,
            false,
            annex_b_collisions,
        );
        function_scope
    }

    /// The local slots of the function declarations a body declares at its top level, which hoist into its scope. A
    /// parameter's slot is none: an `arguments` object aliases it, and a write through that is no store to the slot.
    pub(super) fn declared_function_slots(
        &mut self,
        body: &[Statement<'_>],
        locals: &[Atom],
        params: usize,
    ) -> Vec<u16> {
        let mut slots = Vec::new();
        for statement in body {
            let Statement::FunctionDeclaration(function) = statement else {
                continue;
            };
            let Some(identifier) = function.id.as_ref() else {
                continue;
            };
            let atom = self.atom(identifier.name.as_str());
            if let Some(slot) = locals
                .iter()
                .position(|local| *local == atom)
                .filter(|slot| *slot >= params)
            {
                slots.extend(u16::try_from(slot).ok());
            }
        }
        slots
    }

    fn collect_locals_into(
        &mut self,
        body: &[Statement<'_>],
        output: &mut Vec<Atom>,
        seen: &mut FxHashSet<Atom>,
        function_scope: &mut FxHashSet<Atom>,
        strict: bool,
        implicit_arguments_binding: bool,
        nested: bool,
        annex_b_collisions: &early::AnnexBCollisions,
    ) {
        LocalsWalk {
            compiler: self,
            output,
            seen,
            function_scope,
            strict,
            implicit_arguments_binding,
            annex_b_collisions,
        }
        .statements(body, nested);
    }
}

mod walk;
use walk::LocalsWalk;
