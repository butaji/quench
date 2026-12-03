//! The header words of growing arrays in a residual function (`array_cache`): an access reads its array's values pointer
//! and length word from the variables the table keeps current, and loads them only where the table has no key current.
use super::emit::{Emitter, Held};
use super::heap::{GROWN_LENGTH, GROWN_VALUES};
use super::kinds::{self, Val};
use super::lower::Key;
use quench_layers::engine::closed::{self, ValuesAt};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::Register;
use quench_runtime::staged::sealed;

impl Emitter<'_, '_> {
    /// Defines every keyed register's header variables to zero on entry, so no path reads them undefined.
    pub(super) fn define_header_entry(&mut self) {
        for register in self.arrays.registers().to_vec() {
            let values = code::constant(self.b, self.module.pointer, 0);
            let length = code::constant(self.b, ir::types::I32, 0);
            self.define_header(register, values, length);
        }
    }

    /// Loads `array`'s header words into the variables of `register` where its key is not current at `pc`, so the
    /// words an access at `pc` reads (`header_values`, `header_length`) are current on every path to it.
    pub(super) fn ensure_header(&mut self, pc: usize, register: Register, array: ir::Value) {
        if self.arrays.keyed(register) && !self.arrays.available(pc, register) {
            let (values, length) = self.load_header(array);
            self.define_header(register, values, length);
        }
    }

    /// Reloads the header variables of `register` after a growth edge made room in its array (`reserve_past_length`).
    pub(super) fn reload_header(&mut self, register: Register, array: ir::Value) {
        if self.arrays.keyed(register) {
            let (values, length) = self.load_header(array);
            self.define_header(register, values, length);
        }
    }

    /// The pointer `register` holds, the record of the array an element row reads or stores through.
    pub(super) fn register_pointer(
        &mut self,
        state: &[Val],
        register: Register,
    ) -> Result<ir::Value, String> {
        let kind = kinds::register(state, register)?;
        match self.read(usize::from(register), &kind) {
            Held::Pointer(array) => Ok(array),
            _ => Err("an element access of no array".into()),
        }
    }

    /// The values pointer of the growing array `base` holds, as an element plan reads it (`ValuesAt`).
    pub(super) fn values_of(&mut self, state: &[Val], base: Register) -> Result<ValuesAt, String> {
        let array = self.register_pointer(state, base)?;
        Ok(ValuesAt::Held(self.header_values(base, array)))
    }

    /// The length word of the growing array `base` holds, as an element plan reads it.
    pub(super) fn length_of(&mut self, state: &[Val], base: Register) -> Result<ir::Value, String> {
        let array = self.register_pointer(state, base)?;
        Ok(self.header_length(base, array))
    }

    /// The values pointer of `array`, the array `register` holds: its variable where keyed, else its record's word.
    pub(super) fn header_values(&mut self, register: Register, array: ir::Value) -> ir::Value {
        if self.arrays.keyed(register) {
            let var = self.vars.get(self.b, Key::GrownValues(register));
            return self.b.use_var(var);
        }
        closed::field_read(
            self.b,
            array,
            sealed::Place::word(GROWN_VALUES, sealed::Held::Word),
        )
    }

    /// The length word of `array`, the array `register` holds: its variable where keyed, else its record's word.
    pub(super) fn header_length(&mut self, register: Register, array: ir::Value) -> ir::Value {
        if self.arrays.keyed(register) {
            let var = self.vars.get(self.b, Key::GrownLength(register));
            return self.b.use_var(var);
        }
        closed::field_read(
            self.b,
            array,
            sealed::Place::word(GROWN_LENGTH, sealed::Held::Int32),
        )
    }

    fn load_header(&mut self, array: ir::Value) -> (ir::Value, ir::Value) {
        let values = closed::field_read(
            self.b,
            array,
            sealed::Place::word(GROWN_VALUES, sealed::Held::Word),
        );
        let length = closed::field_read(
            self.b,
            array,
            sealed::Place::word(GROWN_LENGTH, sealed::Held::Int32),
        );
        (values, length)
    }

    fn define_header(&mut self, register: Register, values: ir::Value, length: ir::Value) {
        let var = self.vars.get(self.b, Key::GrownValues(register));
        self.b.def_var(var, values);
        let var = self.vars.get(self.b, Key::GrownLength(register));
        self.b.def_var(var, length);
    }
}
