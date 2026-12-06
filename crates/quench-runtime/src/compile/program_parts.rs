//! The parts of a program's compile (`Compiler::program`) its declarations make: the module
//! records, the early errors, the root's options, and the global declarations its root installs.

use super::*;

impl Compiler<'_> {
    /// The module records of `program` for a module goal: its requests, its import bindings and
    /// its link plan; none outside a module.
    pub(super) fn module_parts(&self, program: &Program<'_>, module_goal: bool) -> ModuleParts {
        ModuleParts {
            requests: if module_goal {
                module_requests(&program.body)
            } else {
                Vec::new()
            },
            imports: if module_goal {
                module_import_bindings(&program.body)
            } else {
                Vec::new()
            },
            link_plan: module_goal
                .then(|| Engine::module_link_plan(&program.body, self.source))
                .flatten(),
        }
    }

    /// Rejects `program`'s early errors, and reserves a slot for each source function and the
    /// root, once: grown by doubling, the slots of a large script stood up to twice its
    /// functions beside its tree.
    #[inline]
    pub(super) fn reserve_early_errors(&mut self, program: &Program<'_>) {
        let (functions, errors) = early::program_early_errors(program, self.root_strict);
        self.functions.reserve_exact(functions + 1);
        for error in errors {
            self.reject(Span::default(), error);
        }
    }

    /// The options of the program's root function, a script, module or eval body.
    pub(super) fn root_options<'b>(
        &self,
        program: &'b Program<'_>,
        async_module: bool,
    ) -> FunctionOptions<'b> {
        FunctionOptions {
            defaults: None,
            directive_completion: program
                .directives
                .last()
                .map(|directive| &directive.expression),
            source_span: None,
            name_binding: None,
            async_function: async_module,
            generator: false,
            class_constructor: false,
            derived_constructor: false,
            non_constructible: false,
            prototype_unobservable: false,
            class_initializer: self
                .eval_context
                .is_some_and(|context| context.class_initializer),
            instance_fields: None,
            instance_private_methods: None,
            super_static: false,
            super_home: self
                .eval_context
                .is_some_and(|context| context.home_atom.is_some()),
            super_home_atom: self.eval_context.and_then(|context| context.home_atom),
            rest_override: false,
            implicit_body: None,
            strict: self.root_strict,
            with_depth: 0,
        }
    }

    /// Interns the global lexical and immutable names of `program`. The root's lexicals are known
    /// before its nested functions compile, which read them by declaration index
    /// (`LoadGlobalLexical`). Only a script's own are global.
    pub(super) fn global_declaration_atoms(
        &mut self,
        program: &Program<'_>,
        module_goal: bool,
    ) -> (Vec<Atom>, Vec<Atom>) {
        let (global_lexical_names, global_immutable_names) =
            Self::global_declaration_names(&program.body);
        let global_lexical_atoms: Vec<_> = global_lexical_names
            .iter()
            .map(|name| self.atom(name))
            .collect();
        let global_immutable_atoms: Vec<_> = global_immutable_names
            .iter()
            .map(|name| self.atom(name))
            .collect();
        self.root_lexical_atoms = if module_goal || self.eval_context.is_some() {
            std::borrow::Cow::Borrowed(&[])
        } else {
            std::borrow::Cow::Owned(global_lexical_atoms.clone())
        };
        (global_lexical_atoms, global_immutable_atoms)
    }

    /// Installs the global declarations of `program` on its root: its lexical and immutable
    /// names, its function and var names, and the annex B function names a sloppy script declares
    /// as vars. A sloppy script's var accesses to the globals lower to the global environment.
    pub(super) fn install_global_declarations(
        &mut self,
        program: &Program<'_>,
        lexical: Vec<Atom>,
        immutable: Vec<Atom>,
        strict_script: bool,
    ) {
        let function_atoms = self.global_function_atoms(program);
        let (var_atoms, annex_b_atoms) = self.global_var_atoms(program, strict_script);
        if let Some(root) = self.functions.first_mut() {
            root.set_global_declarations(
                crate::bytecode::GlobalDeclarations::new(
                    lexical,
                    var_atoms,
                    function_atoms,
                    annex_b_atoms,
                    immutable,
                )
                .boxed(),
            );
            // A strict eval's vars are its own bindings, not the global object's.
            if !self.script.module_goal && !(self.eval_context.is_some() && strict_script) {
                lower_global_var_accesses(root);
            }
        }
    }

    /// The atoms of the top-level function declarations of `program`.
    fn global_function_atoms(&mut self, program: &Program<'_>) -> Vec<Atom> {
        let global_function_names: Vec<_> = program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::FunctionDeclaration(function) => function
                    .id
                    .as_ref()
                    .map(|identifier| identifier.name.to_string()),
                _ => None,
            })
            .collect();
        global_function_names
            .iter()
            .map(|name| self.atom(name))
            .collect()
    }

    /// The atoms of the global var names of `program`, and of the annex B function names a sloppy
    /// script declares as vars too.
    fn global_var_atoms(
        &mut self,
        program: &Program<'_>,
        strict_script: bool,
    ) -> (Vec<Atom>, Vec<Atom>) {
        let (mut global_var_names, global_annex_b_var_names) =
            self.global_var_names(program, strict_script);
        global_var_names.sort();
        global_var_names.dedup();
        let var_atoms = global_var_names
            .iter()
            .map(|name| self.atom(name))
            .collect();
        let annex_b_atoms = global_annex_b_var_names
            .iter()
            .map(|name| self.atom(name))
            .collect();
        (var_atoms, annex_b_atoms)
    }

    /// The var names of `program`, and the annex B function names a sloppy script declares as
    /// vars too: those no direct declaration or collision keeps apart.
    fn global_var_names(
        &self,
        program: &Program<'_>,
        strict_script: bool,
    ) -> (Vec<String>, Vec<String>) {
        let mut global_var_names = early::collect_var_names(&program.body);
        let mut global_annex_b_var_names = Vec::new();
        for statement in &program.body {
            if let Statement::FunctionDeclaration(function) = statement
                && let Some(identifier) = &function.id
            {
                global_var_names.push(identifier.name.to_string());
            }
        }
        if !strict_script {
            let collisions = self.annex_b_collisions(&program.body);
            let direct_functions: FxHashSet<_> = program
                .body
                .iter()
                .filter_map(|statement| match statement {
                    Statement::FunctionDeclaration(function) => Some(function.span.start),
                    _ => None,
                })
                .collect();
            global_annex_b_var_names = early::annex_b_function_names(&program.body)
                .into_iter()
                .filter(|(span, _)| !direct_functions.contains(span) && !collisions.contains(*span))
                .map(|(_, name)| name)
                .collect();
            global_var_names.extend(global_annex_b_var_names.iter().cloned());
        }
        (global_var_names, global_annex_b_var_names)
    }

    /// Reports the tables of the program that grow with its function count, once the whole
    /// module has been lowered: the tables that grow with the number of functions rather than
    /// with the source.
    #[cfg(feature = "profile-memory")]
    pub(super) fn report_program_tables(&self) {
        if crate::trace::Channel::Memory.on() {
            let records = self.functions.len();
            eprintln!(
                "{{\"kind\":\"quench-compiler-memory\",\"name\":{:?},\"functions\":{},\"early_replays\":{},\"early_replay_capacity\":{},\"function_exits\":{},\"function_facts\":{},\"atoms_added\":{},\"atom_index\":{},\"atom_index_capacity\":{},\"deferred_name_bindings\":{}}}",
                self.source,
                records,
                self.replays.early_replays.len(),
                self.replays.early_replays.capacity(),
                self.replays.function_exits.capacity()
                    * std::mem::size_of::<replay::TableCursors>(),
                self.replays.function_facts.capacity()
                    * std::mem::size_of::<capture_layout::FunctionFacts>(),
                self.atoms.len(),
                self.atoms.index_len(),
                self.atoms.index_capacity(),
                self.names.deferred_name_bindings.len(),
            );
        }
    }
}

/// The lowered operation of a root's var access `op` to `slot`: a local load or store of a
/// global var becomes an environment access (`None` for any other).
fn lower_global_var(
    op: Op,
    slot: impl FnOnce() -> usize,
    local_atoms: &[Atom],
    global_var_atoms: &[Atom],
) -> Option<Op> {
    let replacement = if op == LOCAL_LOAD_OP {
        ENV_LOAD_OP
    } else if op == LOCAL_STORE_OP {
        ENV_STORE_OP
    } else {
        return None;
    };
    local_atoms
        .get(slot())
        .is_some_and(|atom| global_var_atoms.contains(atom))
        .then_some(replacement)
}

/// Lowers the accesses of the root's global vars, in its wide and narrow instructions alike.
fn lower_global_var_accesses(root: &mut BcFunction) {
    let global_var_atoms = root.global_var_atoms().to_vec();
    for instruction in &mut root.code {
        if let Some(op) = lower_global_var(
            instruction.op(),
            || instruction.local_slot(),
            &root.local_atoms,
            &global_var_atoms,
        ) {
            instruction.set_op(op);
        }
    }
    for instruction in &mut root.wide {
        if let Some(op) = lower_global_var(
            instruction.op(),
            || instruction.local_slot(),
            &root.local_atoms,
            &global_var_atoms,
        ) {
            instruction.set_op(op);
        }
    }
}
