use super::*;

impl Vm {
    /// The step of `get_property_chain` from a link that holds no own answer to its prototype: a
    /// record's or an array's prototype, a primitive's prototype, or the prototype of a cell with
    /// its own prototype link. Ends the read where the link has no object.
    pub(super) fn chain_step_holder(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
    ) -> ControlFlow<Result<Value, JsError>, Value> {
        if let Some(data) = self.heap.object_record(object) {
            return ControlFlow::Continue(data.proto());
        }
        if object.direct_array_index().is_some() {
            return ControlFlow::Continue(
                self.heap
                    .object(object)
                    .expect("live direct array retains its object header")
                    .proto(),
            );
        }
        if self.heap.symbol_data(object).is_some() {
            return self.symbol_chain_step(object, atom);
        }
        self.cell_chain_step(p, object, atom)
    }

    /// The step of `chain_step_holder` from a symbol primitive: its `description`, `toString` and
    /// `valueOf` answer the read, and any other name moves on to the symbol prototype. The
    /// description is copied from the record, which no clone of it is needed for.
    fn symbol_chain_step(
        &mut self,
        object: Value,
        atom: Atom,
    ) -> ControlFlow<Result<Value, JsError>, Value> {
        match self.atom_name(atom) {
            "description" => ControlFlow::Break(Ok(self.symbol_chain_description(object))),
            "toString" => ControlFlow::Break(Ok(self.native_value(Native::SymbolToString))),
            "valueOf" => ControlFlow::Break(Ok(self.native_value(Native::SymbolValueOf))),
            _ => ControlFlow::Continue(
                self.primitive_prototype(object)
                    .unwrap_or(self.proto.object),
            ),
        }
    }

    /// The `description` of the symbol `object`, as a string value, or `undefined` for a symbol
    /// without one.
    fn symbol_chain_description(&mut self, object: Value) -> Value {
        let description = self
            .heap
            .symbol_data(object)
            .and_then(|symbol| symbol.description.as_deref())
            .map(String::from);
        description.map_or(Value::UNDEFINED, |text| {
            self.heap.alloc_string(text.as_str().into())
        })
    }

    /// The step of `chain_step_holder` from a cell that is no record: a string answers its indices
    /// and length and reads its prototype, and the other cells pass to the prototype their object
    /// record holds. Ends the read where the cell has no object.
    fn cell_chain_step(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
    ) -> ControlFlow<Result<Value, JsError>, Value> {
        if let Some(prototype) = self.cell_record_proto(object) {
            return ControlFlow::Continue(prototype);
        }
        if let Some(length) = self.heap.string(object).map(|v| v.len()) {
            return self.string_chain_step(p, object, atom, length);
        }
        match self.heap.get(object) {
            Some(Cell::BigInt(_)) => ControlFlow::Continue(
                self.primitive_prototype(object)
                    .unwrap_or(self.proto.object),
            ),
            _ => match self.heap.object(object) {
                Some(x) => ControlFlow::Continue(x.proto()),
                None => ControlFlow::Break(Ok(Value::UNDEFINED)),
            },
        }
    }

    /// The prototype link of a cell that holds its object record in its own variant (a buffer, a view,
    /// a date, a temporal value, a weak collection and the like). `None` for the other cells.
    fn cell_record_proto(&self, object: Value) -> Option<Value> {
        match self.heap.get(object) {
            Some(Cell::ArrayBuffer { object: x, .. }) => Some(x.proto()),
            Some(Cell::TypedArray { object: x, .. }) => Some(x.proto()),
            Some(Cell::DataView { object: x, .. }) => Some(x.proto()),
            Some(Cell::Date { object: x, .. })
            | Some(Cell::TemporalDuration { object: x, .. })
            | Some(Cell::TemporalPlainDate { object: x, .. })
            | Some(Cell::TemporalPlainDateTime { object: x, .. })
            | Some(Cell::TemporalPlainMonthDay { object: x, .. })
            | Some(Cell::TemporalPlainYearMonth { object: x, .. })
            | Some(Cell::TemporalZonedDateTime { object: x, .. })
            | Some(Cell::TemporalInstant { object: x, .. }) => Some(x.proto()),
            Some(Cell::ShadowRealm { object: x, .. }) => Some(x.proto()),
            Some(Cell::RegExp { object: x, .. }) => Some(x.proto()),
            Some(Cell::WeakMap { object: x, .. }) | Some(Cell::WeakSet { object: x, .. }) => {
                Some(x.proto())
            }
            Some(Cell::WeakRef { object: x, .. }) => Some(x.proto()),
            Some(Cell::FinalizationRegistry { object: x, .. }) => Some(x.proto()),
            _ => None,
        }
    }

    /// The step of `cell_chain_step` from a string: its indices and `length` answer the read, and
    /// any other name reads from the string prototype.
    fn string_chain_step(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        length: usize,
    ) -> ControlFlow<Result<Value, JsError>, Value> {
        if p.key_rule == crate::bytecode::KeyRule::TypedValue {
            let key = self.atom_string(atom);
            return ControlFlow::Break(self.invoke_meta_index(p, object, key));
        }
        if self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
            && let Some(index) = super::object_static::array_index(self.atom_name(atom))
            && let Some(unit) = self.string_index_value(object, index as usize)
        {
            return ControlFlow::Break(Ok(unit));
        }
        if atom == self.atom.length {
            return ControlFlow::Break(Ok(Value::number(length as f64)));
        }
        let prototype = self
            .primitive_prototype(object)
            .unwrap_or(self.proto.string);
        ControlFlow::Break(self.get_property_with_receiver(p, prototype, atom, object))
    }
}
