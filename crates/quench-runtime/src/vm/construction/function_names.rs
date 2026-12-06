//! Function construction: function names.

use super::*;

impl Vm {
    pub(in crate::vm) fn string_constructor_argument(&mut self, args: &[Value]) -> Value {
        args.first().copied().unwrap_or_else(|| {
            self.core
                .heap
                .alloc_string(super::super::wtf16::JsString::from_str(""))
        })
    }

    pub(in crate::vm) fn string_constructor_value(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let argument = self.string_constructor_argument(args);
        let text = self.coerce_js_string(p, argument)?;
        Ok(self.core.heap.alloc_string(text))
    }

    /// SetFunctionName of `function` to the program atom `name` at cache `site`: the staged naming
    /// row along the edge the site recorded (`named_by_transition`), else the general naming, which
    /// records the edge it made for the next one.
    pub fn set_function_name(
        &mut self,
        p: &ResidualProgram,
        function: Value,
        (name, site): (Atom, u16),
    ) -> Result<(), JsError> {
        if (name as usize) >= p.atoms.len() {
            return Err(JsError("function name atom is invalid".into()));
        }
        if self.named_by_transition(function, name, site) {
            return Ok(());
        }
        // A program's atom ids are the VM's, so the name's atom is known without interning.
        let before = self
            .object_data(function)
            .map(|data| (data.shape(), data.layout_id()));
        let value = self
            .inferred_function_name_slot(function)
            .map(|slot| (slot, self.atom_string(name)));
        if let (Some((slot, value)), Some(before)) = (value, before) {
            self.core.heap.property_set(function, slot, value);
            self.capture_function_name_for_atom(function, name);
            self.record_function_name_edge(site, function, name, (before, slot));
        }
        Ok(())
    }

    /// The word of the empty string every anonymous closure starts with as its name
    /// (`closure_in_realm`), `DELETED` before any exists, which no name slot holds.
    pub fn empty_string_word(&self) -> Value {
        self.core
            .heap
            .atom_string(self.atom_state.runtime_atoms.empty, true)
            .unwrap_or(Value::DELETED)
    }

    /// The string value spelling `atom`, shared for program atoms and the anonymous name.
    /// Other dynamic atoms grow with guest input, so their strings stay collectable.
    pub fn atom_string(&mut self, atom: Atom) -> Value {
        let keep = (atom as usize) < self.atom_state.atom_text.len()
            || atom == self.atom_state.runtime_atoms.empty;
        self.atom_string_kept(atom, keep)
    }

    /// `atom`'s string: the one the heap records as spelling it (`Heap::atom_string`), or a
    /// new one registered there. A kept string is a root; program atoms are kept always, a
    /// dynamic atom only where its kind bounds how many there can be, as a function's name
    /// is. Any other atom's string lives as long as something else holds it.
    pub(super) fn atom_string_kept(&mut self, atom: Atom, keep: bool) -> Value {
        if let Some(value) = self.core.heap.atom_string(atom, keep) {
            return value;
        }
        let value = self.core.heap.alloc_string(self.atom_value(atom));
        self.core.heap.register_string_atom(value, atom, keep);
        value
    }

    pub fn set_function_name_key(&mut self, function: Value, key: Value, prefix: u32) {
        // A string key is its own name: strings are immutable, so the closure shares the key's
        // record instead of copying its text into a new one for every closure made with it.
        if prefix == crate::bytecode::FUNCTION_NAME_PREFIX_NONE
            && self.core.heap.string(key).is_some()
        {
            if let Some(slot) = self.inferred_function_name_slot(function) {
                self.core.heap.property_set(function, slot, key);
                self.capture_function_name(function, key);
            }
            return;
        }
        let name = match self.core.heap.get(key) {
            _ if let Some(value) = self.core.heap.string(key) => value.to_string(),
            _ if let Some(description) = self.core.heap.symbol_data(key) => description
                .as_ref()
                .map_or_else(String::new, |description| format!("[{}]", description)),
            _ => return,
        };
        let name = match prefix {
            crate::bytecode::FUNCTION_NAME_PREFIX_GETTER => format!("get {name}"),
            crate::bytecode::FUNCTION_NAME_PREFIX_SETTER => format!("set {name}"),
            _ => name,
        };
        self.set_function_name_text(function, name);
    }

    pub(in crate::vm) fn set_function_name_text(&mut self, function: Value, text: String) {
        let Some(slot) = self.inferred_function_name_slot(function) else {
            return;
        };
        let value = self.core.heap.alloc_string(text.into());
        self.core.heap.property_set(function, slot, value);
        self.capture_function_name(function, value);
    }

    /// The slot of a function's own `name` while it still holds the empty name an anonymous
    /// function definition starts with, which SetFunctionName replaces; `None` for anything
    /// else, which keeps its name.
    pub(super) fn inferred_function_name_slot(&self, function: Value) -> Option<usize> {
        if !self.core.heap.is_function_value(function) {
            return None;
        }
        let name_atom = self.atom_state.runtime_atoms.name;
        let current = self
            .own_property(function, name_atom)
            .unwrap_or(Value::UNDEFINED);
        if !self
            .heap
            .string(current)
            .is_some_and(|value| value.units().is_empty())
        {
            return None;
        }
        self.shape_slot(self.object_data(function)?.shape(), name_atom)
    }
}
