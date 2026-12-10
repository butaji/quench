//! Global, declared, and module-environment declarations of a function.

#[allow(unused_imports)]
use super::*;

impl Function {
    /// Releases the spare capacity of the tables a compilation grew, once it is finished.
    #[inline]
    pub(crate) fn shrink_to_fit(&mut self) {
        crate::compile::trim_slack(&mut self.code);
        crate::compile::trim_slack(&mut self.wide);
    }

    /// The TypeScript parameter types, by argument index (`FunctionRare::declared_parameters`).
    #[inline]
    pub fn declared_parameters(&self) -> &[u16] {
        match &self.rare {
            Some(rare) => &rare.declared_parameters[..],
            None => &[],
        }
    }

    /// The class constructor's instance initializer (`FunctionRare::instance_initializer`).
    #[inline]
    pub fn instance_initializer(&self) -> Option<u32> {
        self.rare
            .as_deref()
            .and_then(|rare| rare.instance_initializer)
    }

    /// Sets the TypeScript parameter types, boxing the rare parts on first use.
    #[inline]
    pub(crate) fn set_declared_parameters(&mut self, languages: crate::heap::ThinBoxSlice<u16>) {
        self.rare
            .get_or_insert_with(Default::default)
            .declared_parameters = languages;
    }

    /// Sets the instance initializer, boxing the rare parts on first use.
    #[inline]
    pub(crate) fn set_instance_initializer(&mut self, initializer: u32) {
        self.rare
            .get_or_insert_with(Default::default)
            .instance_initializer = Some(initializer);
    }

    /// Sets what a Script or eval body declares globally (`FunctionRare::global_declarations`).
    pub(crate) fn set_global_declarations(
        &mut self,
        declarations: Option<Box<GlobalDeclarations>>,
    ) {
        if declarations.is_some() || self.rare.is_some() {
            self.rare
                .get_or_insert_with(Default::default)
                .global_declarations = declarations;
        }
    }

    #[inline]
    pub(super) fn global_declarations_or_none(&self) -> Option<&GlobalDeclarations> {
        self.rare
            .as_deref()
            .and_then(|rare| rare.global_declarations.as_deref())
    }

    #[inline]
    pub fn global_lexical_atoms(&self) -> &[Atom] {
        self.global_declarations_or_none()
            .map_or(&[], |declarations| &declarations.lexical)
    }

    /// Each declared global lexical with its realm index slot (`GlobalDeclarations::slots`).
    pub(crate) fn global_lexical_slots(
        &self,
    ) -> impl Iterator<Item = (Atom, &std::cell::Cell<u16>)> {
        self.global_declarations_or_none()
            .into_iter()
            .flat_map(|declarations| {
                declarations
                    .lexical
                    .iter()
                    .copied()
                    .zip(declarations.slots.iter())
            })
    }

    /// The atom and realm index slot of the global lexical declaration `index`.
    pub(crate) fn global_lexical_declaration(
        &self,
        index: u32,
    ) -> Option<(Atom, &std::cell::Cell<u16>)> {
        let declarations = self.global_declarations_or_none()?;
        let index = index as usize;
        Some((
            *declarations.lexical.get(index)?,
            declarations.slots.get(index)?,
        ))
    }

    #[inline]
    pub fn global_var_atoms(&self) -> &[Atom] {
        self.global_declarations_or_none()
            .map_or(&[], |declarations| &declarations.var)
    }

    #[inline]
    pub fn global_function_atoms(&self) -> &[Atom] {
        self.global_declarations_or_none()
            .map_or(&[], |declarations| &declarations.function)
    }

    #[inline]
    pub fn global_annex_b_var_atoms(&self) -> &[Atom] {
        self.global_declarations_or_none()
            .map_or(&[], |declarations| &declarations.annex_b_var)
    }

    /// The slots a module body's environment holds for its importers and linker: its imports
    /// (whatever their phase), its exported locals and its hoisted functions, which `link_plan`
    /// names and the linker addresses by slot. The body's other bindings are its own.
    pub(crate) fn module_environment_slots<'a>(
        &'a self,
        link_plan: &'a ModuleLinkPlan,
        imports: &'a [ModuleImportBinding],
        atom_text: impl Fn(Atom) -> Option<&'a str> + 'a,
    ) -> impl Iterator<Item = u16> + 'a {
        // A set, once: a large module's locals against its whole link plan was quadratic.
        let linked: rustc_hash::FxHashSet<&str> = imports
            .iter()
            .map(|import| import.local.as_str())
            .chain(
                link_plan
                    .locals
                    .iter()
                    .chain(&link_plan.hoisted_functions)
                    .map(|(local, _)| local.as_str()),
            )
            .collect();
        self.local_atoms
            .iter()
            .enumerate()
            .filter(move |(_, atom)| atom_text(**atom).is_some_and(|name| linked.contains(name)))
            .filter_map(|(slot, _)| u16::try_from(slot).ok())
    }

    /// The local slots of a Script's or eval's root that the realm and later code address by
    /// slot: a Script's every global declaration (`GlobalDeclarations`); a sloppy eval's var
    /// and function names, which are the global object's; none of a strict eval's, whose
    /// declarations are all its own (`ResidualProgram::root_variables_are_local`).
    pub(crate) fn global_declaration_slots(&self, eval: bool) -> impl Iterator<Item = u16> + '_ {
        // A set over the local names' atom ids, built once: a bundle's thousands of locals
        // against its declarations was quadratic. Only a local's own atom is ever probed, so
        // a declared atom past the largest local atom is not needed.
        let bound = self
            .local_atoms
            .iter()
            .map(|atom| *atom as usize + 1)
            .max()
            .unwrap_or(0);
        let mut declared = crate::bitset::BitSet::new(bound);
        let declared_atoms = self
            .global_declarations_or_none()
            .filter(|_| !(eval && self.strict))
            .into_iter()
            .flat_map(|declarations| {
                let lexical: &[Atom] = if eval { &[] } else { &declarations.lexical };
                let immutable: &[Atom] = if eval { &[] } else { &declarations.immutable };
                lexical
                    .iter()
                    .chain(&declarations.var)
                    .chain(&declarations.function)
                    .chain(&declarations.annex_b_var)
                    .chain(immutable)
                    .copied()
            });
        for atom in declared_atoms {
            declared.checked_insert(atom as usize);
        }
        self.local_atoms
            .iter()
            .enumerate()
            .filter(move |(_, atom)| declared.contains(**atom as usize))
            .filter_map(|(slot, _)| u16::try_from(slot).ok())
    }

    #[inline]
    pub fn global_immutable_atoms(&self) -> &[Atom] {
        self.global_declarations_or_none()
            .map_or(&[], |declarations| &declarations.immutable)
    }
}
