//! Declaration of a script's or module's global lexical names, functions and vars on the global
//! object, checked against the realm's existing bindings.

use super::*;

impl Vm {
    /// Fails the instantiation when a global lexical name exists already or conflicts with a restricted property.
    pub(super) fn check_global_lexical_conflicts(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let Some(root) = program.functions.first() else {
            return Ok(());
        };
        for atom in root.global_lexical_atoms().iter().copied() {
            if self.core.realm.global_lexical_declarations.contains(&atom) {
                return self
                    .syntax_error_result(program, "global lexical declaration already exists")
                    .map(|_| ());
            }
            let key = PropertyKey::string(atom);
            if self.own_property(self.core.realm.globals, atom).is_some()
                && self
                    .property_attributes(self.core.realm.globals, key)
                    .is_some_and(|attributes| !attributes.configurable)
            {
                return self
                    .syntax_error_result(
                        program,
                        "global lexical declaration conflicts with restricted property",
                    )
                    .map(|_| ());
            }
        }
        Ok(())
    }

    /// Declares the script's or module's lexical names, and checks them against its var names.
    pub(super) fn declare_global_lexical_names(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let Some(root) = program.functions.first() else {
            return Ok(());
        };
        let declared = root
            .global_lexical_atoms()
            .iter()
            .fold(false, |declared, &atom| {
                self.core.realm.global_lexical_declarations.insert(atom) | declared
            });
        if declared {
            self.note_global_lexical_names();
        }
        self.core.realm.immutable_global_lexical_bindings.extend(
            root.global_immutable_atoms()
                .iter()
                .copied()
                .filter(|atom| root.global_lexical_atoms().contains(atom)),
        );
        self.check_global_var_conflicts(program, root)?;
        // A script's lexical bindings exist from instantiation, in their temporal dead zone until the
        // declaration initializes them (`StoreGlobalLexical` with `initialize`). They are created once
        // the var conflict check passes, so a script refused for a conflicting name creates none.
        if program.kind == crate::bytecode::ProgramKind::Script {
            for atom in root.global_lexical_atoms().iter().copied() {
                self.bind_global_lexical(atom, Value::DELETED);
            }
        }
        Ok(())
    }

    /// Fails when a global var name of `root` is already a global lexical declaration.
    fn check_global_var_conflicts(
        &mut self,
        program: &ResidualProgram,
        root: &crate::bytecode::FunctionSlot,
    ) -> Result<(), JsError> {
        if root
            .global_var_atoms()
            .iter()
            .any(|atom| self.core.realm.global_lexical_declarations.contains(atom))
        {
            return self
                .syntax_error_result(
                    program,
                    "global var declaration conflicts with lexical binding",
                )
                .map(|_| ());
        }
        Ok(())
    }

    /// Declares a global function whose name the global object lacks: a writable, enumerable data property.
    fn create_global_function(
        &mut self,
        program: &ResidualProgram,
        atom: Atom,
        key: PropertyKey,
    ) -> Result<(), JsError> {
        if self
            .object_data(self.core.realm.globals)
            .is_some_and(|object| !object.is_extensible())
        {
            return Err(self.type_error(program, "cannot declare global function".into()));
        }
        self.set_property(self.core.realm.globals, atom, Value::UNDEFINED)?;
        self.set_property_attributes(
            self.core.realm.globals,
            key,
            PropertyAttributes {
                writable: true,
                enumerable: true,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    /// Declares the script's or module's global functions on the global object.
    pub(super) fn declare_global_functions(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let Some(root) = program.functions.first() else {
            return Ok(());
        };
        for atom in root.global_function_atoms().iter().copied() {
            let key = PropertyKey::string(atom);
            let Some(attributes) = self.property_attributes(self.core.realm.globals, key) else {
                self.create_global_function(program, atom, key)?;
                continue;
            };
            if attributes.configurable {
                self.set_property_attributes(
                    self.core.realm.globals,
                    key,
                    PropertyAttributes {
                        writable: true,
                        enumerable: true,
                        configurable: false,
                        accessor: false,
                        getter: None,
                        setter: None,
                    },
                );
            } else if !attributes.permits_global_function_declaration() {
                return Err(self.type_error(program, "cannot declare global function".into()));
            }
        }
        Ok(())
    }

    /// Declares the script's or module's global vars on the global object.
    pub(super) fn declare_global_vars(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let Some(root) = program.functions.first() else {
            return Ok(());
        };
        for atom in root.global_var_atoms().iter().copied() {
            if self.own_property(self.core.realm.globals, atom).is_some() {
                continue;
            }
            if self
                .object_data(self.core.realm.globals)
                .is_some_and(|object| !object.is_extensible())
            {
                return Err(self.type_error(program, "cannot declare global var".into()));
            }
            self.set_property_with_attributes(
                self.core.realm.globals,
                atom,
                Value::UNDEFINED,
                PropertyAttributes {
                    writable: true,
                    enumerable: true,
                    configurable: false,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            )?;
        }
        Ok(())
    }
}
