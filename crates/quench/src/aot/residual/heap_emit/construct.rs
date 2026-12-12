//! The constructions and errors of a residual function (`heap_emit`): `new` of a known function allocates its object of the
//! class of the copy that runs, and fills it as the constructor's `this`; `new` of an intrinsic builds the intrinsic's
//! value; an error record is its class word, then its message's bytes and length (`unwind::ERROR_WORDS`).
use super::super::emit::{Emitter, Held};
use super::super::kinds::{self, Intrinsic, Val};
use super::super::lower::Edge;
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Handler, Register, RegisterWindow};
use quench_runtime::staged::machine::{MachineScalar, Relation};
use quench_runtime::staged::sealed;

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
            Val::Bound(function) => {
                let Held::Pointer(record) = self.read(usize::from(callee), &Val::Bound(function))
                else {
                    return Err("a bound construction of no record".into());
                };
                (function, Some(record))
            }
            kind => return self.constructed_intrinsic(pc, state, kind, window),
        };
        // The object is the class of the copy that runs (`heap::construct`), whose origin's prototype holds its defaults.
        let body = self.module.analysis.bodies.callee(self.index, pc, class);
        let constructor = self.constructor_of(body, record.is_some());
        let object = self.constructed(pc, body, (constructor, record.is_none()));
        self.null_defaults(object, body)?;
        // A construction whose constructor's body follows it unfolded only allocates (`Bodies::allocates_only`).
        if !self.module.analysis.bodies.allocates_only(self.index, pc) {
            self.call_function(state, constructor, record, Some(object), window)?;
        }
        Ok(Held::Pointer(object))
    }

    /// The function a construction of the class `body` runs: a bound construction its own constructor (its record is the
    /// forwarded method's maker, not the class's), else the method its forwarding runs (`forwarded_constructor`).
    fn constructor_of(&self, body: u32, bound: bool) -> u32 {
        let (program, analysis) = (self.module.program, self.module.analysis);
        match bound {
            true => body,
            false => super::super::call_emit::forwarded_constructor(program, analysis, body).unwrap_or(body),
        }
    }

    /// The fields a fresh object's prototype holds `null` for start as `null` (`heap::Facts::defaults`).
    fn null_defaults(&mut self, object: ir::Value, body: u32) -> Result<(), String> {
        let facts = &self.module.analysis.facts;
        let defaults = facts
            .defaults
            .get(self.module.analysis.bodies.origin(body))
            .into_iter()
            .flatten()
            .filter_map(|&atom| facts.field(body, atom).map(|field| (atom, field)))
            .map(|(atom, (index, kind))| {
                (atom, self.module.analysis.field_offset(body, index), *kind)
            })
            .collect::<Vec<_>>();
        for (atom, offset, kind) in defaults {
            let null = code::constant(self.b, self.module.pointer, 0);
            let place = super::super::object_emit::property_place(offset, &kind, atom)?;
            closed::field_write(self.b, object, place, null);
        }
        Ok(())
    }

    /// A construction whose callee is no program function: `new Date()` (the time value the clock edge reads, which the
    /// Date holds whole), `new Array(n)` of an n known only at run time (a growing array of n holes), `new Array()` and
    /// `new Object()` (the literals `[]` and `{}` of this site), or an intrinsic error (`failure`).
    fn constructed_intrinsic(
        &mut self,
        pc: usize,
        state: &[Val],
        callee: Val,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        match callee {
            Val::Constructor(Intrinsic::Date) => Ok(self.time_value()),
            Val::Constructor(Intrinsic::Array)
                if window.count == 1
                    && self
                        .module
                        .analysis
                        .facts
                        .grown((self.index, pc as u32))
                        .is_some() =>
            {
                let length = self.constructed_length(state, window.base)?;
                self.ranged_holes(pc, length).map(Held::Pointer)
            }
            Val::Constructor(Intrinsic::Array) => self.holes(pc).map(Held::Pointer),
            Val::Constructor(Intrinsic::Object) => Ok(Held::Pointer(self.object_at(pc)?)),
            Val::Constructor(intrinsic) => {
                Ok(Held::Pointer(self.failure(pc, state, intrinsic, window)?))
            }
            callee => Err(format!("a construction of {callee:?}")),
        }
    }

    /// The length `new Array(n)` takes of the `n` in `register`: its int32, where it is one at or above 0. A Number no
    /// int32 holds, or a negative one, restarts the run as the engine's (whose RangeError it raises).
    fn constructed_length(&mut self, state: &[Val], register: Register) -> Result<Held, String> {
        let kind = kinds::register(state, register)?;
        let length = match self.read(usize::from(register), &kind) {
            Held::Number(number, kinds::RANK_NUMBER) => self.int32_or_restart(number),
            Held::Number(int32, _) => int32,
            _ => return Err(format!("an array length of {kind:?}")),
        };
        if kind.range().is_none_or(|range| range.min < 0) {
            let machine = code::scalar_machine(self.b);
            let sized = machine.raw_compare_imm(Relation::SignedGreaterEqual, length, 0);
            self.restart_unless(|b, on, restart| code::branch(b, sized, on, restart));
        }
        Ok(Held::Number(length, kinds::RANK_INT32))
    }

    /// `new Error(message)` (`heap::construct`): an error record (`unwind::ERROR_WORDS`): its class word, then its
    /// message's bytes and length, which the text rows build from the message's pieces (`print::Sink::Text`).
    pub(in crate::aot::residual) fn failure(
        &mut self,
        pc: usize,
        state: &[Val],
        intrinsic: Intrinsic,
        window: RegisterWindow,
    ) -> Result<ir::Value, String> {
        let name = super::super::ops::INTRINSICS
            .iter()
            .find(|(_, row)| *row == intrinsic)
            .map(|(name, _)| *name)
            .ok_or("an intrinsic with no name")?;
        let class = super::super::host::unwind::ERROR_NAMES
            .iter()
            .position(|error| *error == name)
            .ok_or_else(|| format!("a construction of {name}"))?;
        let (bytes, length) = self.error_message(state, window)?;
        Ok(self.error_record(pc, class, bytes, length))
    }

    /// The bytes and length of an error's message, the register at `window`: the message the text rows build from its
    /// pieces, or `null` for both where there is none or it is `undefined`.
    fn error_message(
        &mut self,
        state: &[Val],
        window: RegisterWindow,
    ) -> Result<(ir::Value, ir::Value), String> {
        let pointer = self.module.pointer;
        let message = match window.count {
            0 => None,
            _ => Some(kinds::register(state, window.base)?),
        };
        Ok(match message {
            None | Some(Val::Undefined) => {
                let none = code::constant(self.b, pointer, 0);
                (none, none)
            }
            Some(kind) => self.text_of("", usize::from(window.base), &kind)?,
        })
    }

    /// The bytes and length of the text `prefix` then the value `kind` of frame slot `slot`, which the text rows build.
    fn text_of(
        &mut self,
        prefix: &str,
        slot: usize,
        kind: &Val,
    ) -> Result<(ir::Value, ir::Value), String> {
        use super::super::print::{self, Sink};
        self.edge_call(Edge::TextBegin, &[]);
        if !prefix.is_empty() {
            print::text(self, Sink::Text, prefix);
        }
        print::print(self, Sink::Text, slot, kind)?;
        let length_at = self.length_slot();
        let bytes = self.edge_call(Edge::TextEnd, &[length_at])[0];
        Ok((bytes, code::slot_word(self.b, self.module.pointer, length_at)))
    }

    /// Lua's `error(message)` at `pc` (`builtins::host_call`): it raises an error whose message is `message` after the
    /// location `error` adds at level 1, the line of this call (`quench_lua::stdlib::error_location`). What follows
    /// the call is never reached.
    pub(in crate::aot::residual) fn lua_error(
        &mut self,
        pc: usize,
        state: &[Val],
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let program = self.module.program;
        let line = u32::try_from(pc)
            .ok()
            .and_then(|at| program.source_position(self.index, at))
            .ok_or("an error call with no source line")?
            .line;
        let location = quench_lua::stdlib::error_location(&program.source_name, line);
        let message = kinds::register(state, window.base)?;
        let (bytes, length) = self.text_of(&location, usize::from(window.base), &message)?;
        let error = self.error_record(pc, super::super::host::unwind::ERROR, bytes, length);
        self.throw(pc, error)?;
        let unreached = self.b.create_block();
        self.b.switch_to_block(unreached);
        self.b.seal_block(unreached);
        Ok(Held::Known)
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
        Ok(self.error_record(
            pc,
            super::super::host::unwind::REFERENCE_ERROR,
            bytes,
            length,
        ))
    }

    /// An error record of class word `class` (`unwind::ERROR_NAMES`) and the message of `length` bytes at `bytes`,
    /// allocated at `pc`. A record is built to be thrown, or beside the text rows that build its message: the in-line
    /// fast path of a hot site (`arena_object`) saves nothing there, so outside a region it is the allocating row's.
    pub(in crate::aot::residual) fn error_record(
        &mut self,
        pc: usize,
        class: usize,
        bytes: ir::Value,
        length: ir::Value,
    ) -> ir::Value {
        let pointer = self.module.pointer;
        let words = super::super::host::unwind::ERROR_WORDS;
        let bytes_of = words * super::super::heap::FIELD_BYTES;
        let record = match self.kinds.regions.dies_at_return {
            true => self.allocate(pc, bytes_of, |word| word < words),
            false => {
                let size = code::constant(self.b, pointer, bytes_of as i64);
                self.edge_call(Edge::ArenaAllocate, &[size])[0]
            }
        };
        let class = code::constant(self.b, pointer, class as i64);
        for (word, value) in [class, bytes, length].into_iter().enumerate() {
            closed::field_write(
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
        handler: Handler,
    ) -> Result<Vec<ir::Value>, String> {
        let (landing, normal) =
            code::protected_call(self.b, callee, arguments, self.module.pointer);
        let error = self.b.block_params(landing)[0];
        self.catch(self.at, handler, error)?;
        self.b.switch_to_block(normal);
        Ok(self.b.block_params(normal).to_vec())
    }
}
