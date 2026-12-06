//! The objects and values a construction builds in a residual function: a known constructor's object, the intrinsic
//! constructors' values, and the error records a thrown error or a `ReferenceError` allocates.
use super::*;

impl Emitter<'_, '_> {
    /// A construction of a known function: an object of its class from the arena, which the
    /// function then fills as its `this`.
    pub(in crate::aot::residual) fn construct(
        &mut self,
        pc: usize,
        state: &[Val],
        callee: Register,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let (class, record) = match kinds::register(state, callee)? {
            Val::Closure(class) => (class, None),
            // A bound closure's construction passes its maker's record, as its call does (`Emitter::called`).
            Val::Bound(function) => (function, Some(self.bound_record(callee, function)?)),
            Val::Constructor(intrinsic) => {
                return self.intrinsic_construct(pc, state, intrinsic, window);
            }
            callee => return Err(format!("a construction of {callee:?}")),
        };
        // The object is the class of the copy that runs (`heap::construct`), whose origin's prototype holds its defaults.
        let bodies = &self.module.analysis.bodies;
        let body = bodies.callee(self.index, pc, class);
        let object = self.allocate(
            pc,
            self.module.analysis.object_bytes(body),
            self.tagged_words(body),
        );
        self.tag(object, body);
        self.write_defaults(object, body)?;
        self.call_function(state, body, record, Some(object), window)?;
        Ok(Held::Pointer(object))
    }

    /// The record a bound closure's construction passes: its maker's record, as its call does (`Emitter::called`).
    fn bound_record(&mut self, callee: Register, function: u32) -> Result<ir::Value, String> {
        let Held::Pointer(record) = self.read(usize::from(callee), &Val::Bound(function)) else {
            return Err("a bound construction of no record".into());
        };
        Ok(record)
    }

    /// The value of a construction of an intrinsic constructor (`heap::construct`): a Date's time value, the literals of
    /// this site for `new Array()` and `new Object()`, or an error record (`failure`).
    fn intrinsic_construct(
        &mut self,
        pc: usize,
        state: &[Val],
        intrinsic: Intrinsic,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        match intrinsic {
            // `new Date()`: the time value the clock edge reads, which the Date holds whole (`Val::Date`).
            Intrinsic::Date => {
                let time = self.edge_call(Edge::TimeValue, &[])[0];
                Ok(Held::Number(time, kinds::RANK_NUMBER))
            }
            // `new Array(n)` of an n known only at run time: a growing array of n holes (`heap::construct`).
            Intrinsic::Array
                if window.count == 1
                    && self
                        .module
                        .analysis
                        .facts
                        .grown((self.index, pc as u32))
                        .is_some() =>
            {
                let length = self.read(
                    usize::from(window.base),
                    &kinds::register(state, window.base)?,
                );
                self.ranged_holes(pc, length).map(Held::Pointer)
            }
            // `new Array()` and `new Object()`: the literals `[]` and `{}` of this site (`heap::construct`).
            Intrinsic::Array => self.holes(pc).map(Held::Pointer),
            Intrinsic::Object => Ok(Held::Pointer(self.object_at(pc)?)),
            intrinsic => Ok(Held::Pointer(self.failure(pc, state, intrinsic, window)?)),
        }
    }

    /// The fields the object's prototype holds `null` for start as `null` (`heap::Facts::defaults`): written into `object`,
    /// the object of the copy `body`.
    fn write_defaults(&mut self, object: ir::Value, body: u32) -> Result<(), String> {
        let bodies = &self.module.analysis.bodies;
        let facts = &self.module.analysis.facts;
        let defaults = facts
            .defaults
            .get(bodies.origin(body))
            .into_iter()
            .flatten()
            .filter_map(|atom| facts.field(body, *atom))
            .map(|(index, kind)| (self.module.analysis.field_offset(body, index), kind.clone()))
            .collect::<Vec<_>>();
        for (offset, kind) in defaults {
            let null = code::constant(self.b, self.module.pointer, 0);
            let place = super::object_emit::place(offset, &kind)?;
            quench_layers::engine::closed::field_write(self.b, object, place, null);
        }
        Ok(())
    }

    /// `new Error(message)` (`heap::construct`): an error record (`unwind::ERROR_WORDS`): its class word, then its
    /// message's bytes and length, which the text rows build from the message's pieces (`error_message`).
    pub(in crate::aot::residual) fn failure(
        &mut self,
        pc: usize,
        state: &[Val],
        intrinsic: Intrinsic,
        window: RegisterWindow,
    ) -> Result<ir::Value, String> {
        let class = error_class(intrinsic)?;
        let (bytes, length) = self.error_message(state, window)?;
        Ok(self.error_record(pc, class, bytes, length))
    }

    /// The bytes and length of an error construction's message, which the text rows build from the message's pieces
    /// (`print::Sink::Text`); a construction with no message, or an `undefined` one, has neither.
    fn error_message(
        &mut self,
        state: &[Val],
        window: RegisterWindow,
    ) -> Result<(ir::Value, ir::Value), String> {
        let message = match window.count {
            0 => None,
            _ => Some(kinds::register(state, window.base)?),
        };
        Ok(match message {
            None | Some(Val::Undefined) => {
                let none = code::constant(self.b, self.module.pointer, 0);
                (none, none)
            }
            Some(kind) => {
                self.edge_call(Edge::TextBegin, &[]);
                super::print::print(
                    self,
                    super::print::Sink::Text,
                    usize::from(window.base),
                    &kind,
                )?;
                let length_at = self.length_slot();
                let bytes = self.edge_call(Edge::TextEnd, &[length_at])[0];
                (
                    bytes,
                    code::slot_word(self.b, self.module.pointer, length_at),
                )
            }
        })
    }

    /// The ReferenceError a read of the unbound name `atom` raises (`kinds::unbound`): its message is the engine's,
    /// "`name` is not defined".
    pub(in crate::aot::residual) fn reference_error(
        &mut self,
        pc: usize,
        atom: u32,
    ) -> Result<ir::Value, String> {
        let name = self
            .module
            .program
            .atoms
            .get(atom as usize)
            .ok_or("a name past the atoms")?;
        let message = format!("{name} is not defined");
        let pointer = self.module.pointer;
        let length = code::constant(self.b, pointer, message.len() as i64);
        let bytes = self.data.address(self.b, message.into_bytes(), pointer);
        Ok(self.error_record(pc, super::host::unwind::REFERENCE_ERROR, bytes, length))
    }

    /// An error record of class word `class` (`unwind::ERROR_NAMES`) and the message of `length` bytes at `bytes`,
    /// allocated at `pc`.
    pub(in crate::aot::residual) fn error_record(
        &mut self,
        pc: usize,
        class: usize,
        bytes: ir::Value,
        length: ir::Value,
    ) -> ir::Value {
        let pointer = self.module.pointer;
        let words = super::host::unwind::ERROR_WORDS;
        let record = self.allocate(pc, words * super::heap::FIELD_BYTES, words);
        let class = code::constant(self.b, pointer, class as i64);
        for (word, value) in [class, bytes, length].into_iter().enumerate() {
            quench_layers::engine::closed::field_write(
                self.b,
                record,
                sealed::Place::word(word, sealed::Held::Word),
                value,
            );
        }
        record
    }

    /// A call a handler protects: Cranelift's `try_call`, whose call site names the handler's landing in the site
    /// table (`unwind`), which takes the error the throw passes and goes to the handler (`Emitter::catch`). The call's
    /// results, where it returns.
    pub(in crate::aot::residual) fn protected_call(
        &mut self,
        callee: ir::FuncRef,
        arguments: &[ir::Value],
        handler: quench_runtime::bytecode::Handler,
    ) -> Result<Vec<ir::Value>, String> {
        let (landing, normal) =
            code::protected_call(self.b, callee, arguments, self.module.pointer);
        let error = self.b.block_params(landing)[0];
        self.catch(self.at, handler, error)?;
        self.b.switch_to_block(normal);
        Ok(self.b.block_params(normal).to_vec())
    }
}

/// The class word of the error `intrinsic` constructs: its index in `unwind::ERROR_NAMES`, by the intrinsic's name.
fn error_class(intrinsic: Intrinsic) -> Result<usize, String> {
    let name = super::ops::INTRINSICS
        .iter()
        .find(|(_, row)| *row == intrinsic)
        .map(|(name, _)| *name)
        .ok_or("an intrinsic with no name")?;
    super::host::unwind::ERROR_NAMES
        .iter()
        .position(|error| *error == name)
        .ok_or_else(|| format!("a construction of {name}"))
}
