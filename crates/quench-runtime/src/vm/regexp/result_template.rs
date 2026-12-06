//! RegExp builtins: the recorded layout of exec results and their initialization.

use super::*;

impl Vm {
    /// Gives a fresh exec `result` array its `index`, `input` and `groups` properties: from
    /// the realm's recorded layout when there is one, else by ordinary property creation,
    /// whose resulting layout is then recorded.
    pub(super) fn initialize_regexp_result(
        &mut self,
        result: Value,
        index: Value,
        input: Value,
        groups: Value,
    ) -> Result<(), JsError> {
        let globals = self.core.realm.globals;
        let template = self
            .realm
            .intrinsics
            .regexp_intrinsics
            .get(&globals)
            .and_then(|intrinsics| intrinsics.result_template);
        if let Some(template) = template {
            self.initialize_result_from_template(result, template, [index, input, groups]);
            return Ok(());
        }
        self.initialize_result_by_properties(result, [index, input, groups])
    }

    /// Stores `values` (`index`, `input`, `groups`) into the fresh `result` in the shape the
    /// template's anchor has.
    fn initialize_result_from_template(
        &mut self,
        result: Value,
        template: RegExpResultTemplate,
        values: [Value; 3],
    ) {
        let [index, input, groups] = values;
        let shape = self
            .object_data(template.anchor)
            .expect("RegExp result template anchor is an object")
            .shape();
        let mut properties = [Value::UNDEFINED; REGEXP_RESULT_PROPERTY_COUNT];
        properties[template.index_slot] = index;
        properties[template.input_slot] = input;
        properties[template.groups_slot] = groups;
        self.core
            .heap
            .initialize_object_properties(result, shape, &properties);
    }

    /// Creates the `index`, `input` and `groups` properties of `result` by ordinary property
    /// creation, and records the layout they take as the realm's result template when it has
    /// the result property count.
    fn initialize_result_by_properties(
        &mut self,
        result: Value,
        values: [Value; 3],
    ) -> Result<(), JsError> {
        let [index, input, groups] = values;
        let atoms = [
            self.intern_atom("index"),
            self.intern_atom("input"),
            self.intern_atom("groups"),
        ];
        for (atom, value) in atoms.into_iter().zip([index, input, groups]) {
            self.set_property(result, atom, value)?;
        }
        let slots = atoms.map(|atom| self.object_property_slot(result, PropertyKey::string(atom)));
        let [
            Some((shape, index_slot)),
            Some((_, input_slot)),
            Some((_, groups_slot)),
        ] = slots
        else {
            return Ok(());
        };
        if self.shape_state.shapes[shape as usize].storage_len() != REGEXP_RESULT_PROPERTY_COUNT {
            return Ok(());
        }
        self.record_result_template(result, shape, [index_slot, input_slot, groups_slot]);
        Ok(())
    }

    /// Makes an anchor object of `result`'s prototype and `shape`, and records it with the
    /// `index`, `input` and `groups` slots as the realm's result template.
    fn record_result_template(&mut self, result: Value, shape: u32, slots: [usize; 3]) {
        let globals = self.core.realm.globals;
        let [index_slot, input_slot, groups_slot] = slots;
        let proto = self
            .object_data(result)
            .expect("RegExp result is an array")
            .proto();
        let anchor = self.core.heap.alloc_object_with_properties(
            proto,
            shape,
            &[Value::UNDEFINED; REGEXP_RESULT_PROPERTY_COUNT],
        );
        if let Some(intrinsics) = self
            .core
            .realm
            .intrinsics
            .regexp_intrinsics
            .get_mut(&globals)
        {
            intrinsics.result_template = Some(RegExpResultTemplate {
                anchor,
                index_slot,
                input_slot,
                groups_slot,
            });
        }
    }
}
