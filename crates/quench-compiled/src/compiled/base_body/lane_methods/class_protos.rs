//! The class prototypes a base body's class-typed parameters enter with, each resolved from the value its entry observed.

use super::*;
use quench_runtime::tier_surface::PlainPropertyStorage;
use quench_edge::{ShapeId, LayoutId};

#[quench_macros::ext(CompiledClassProtosVm)]
impl Vm {
    /// The function index of a `constructor` that is a user function (a class constructor's body), if it is one.
    fn constructor_function_index(&self, constructor: Value) -> Option<u32> {
        let Some(quench_runtime::tier_surface::FunctionKind::User(_, index)) = self
            .function_record(constructor)
            .map(quench_runtime::tier_surface::FunctionRecord::kind)
        else {
            return None;
        };
        Some(index)
    }

    /// The prototypes `function`'s class-typed parameters enter with (`DeclaredTypes::parameter_classes`), each resolved
    /// from the value the entry observed in its register (`class_prototype_of`), with the named reads `code` makes of it.
    fn class_prototypes(
        &self,
        program: &ResidualProgram,
        function: u32,
        code: &[WideInstruction],
        parameters: &[Value],
    ) -> Vec<ClassProto> {
        let (Some(declared), Some(body)) = (
            program.declared_types.as_deref(),
            program.function_get(function as usize),
        ) else {
            return Vec::new();
        };
        let Some(start) = body.source_span.map(|span| span.start) else {
            return Vec::new();
        };
        declared
            .parameter_classes
            .iter()
            .filter(|entry| entry.function == start)
            .filter_map(|entry| {
                let register = crate::compiled::region_facts::parameter_register(
                    body,
                    usize::from(entry.parameter),
                )?;
                let value = *parameters.get(register.index())?;
                let param = usize::from(entry.parameter);
                self.class_prototype_of(program, code, (param, register, value), entry.class)
            })
            .collect()
    }

    /// The class prototype the instance `value` in `register` enters with, where it is a direct object whose prototype's
    /// `constructor` is the class constructor (`is_class_constructor`) whose source span starts at `class`. Its members are
    /// the prototype's own data values of the names `code` reads of the register that the instance does not own (its exact
    /// shape holds no such name, else the prototype's value would not be the read's). Which prototype is a choice of what to
    /// fold: the entry checks the receiver's exact shape and link.
    fn class_prototype_of(
        &self,
        program: &ResidualProgram,
        code: &[WideInstruction],
        (param, register, instance): (usize, Register, Value),
        class: u32,
    ) -> Option<ClassProto> {
        instance.direct_object_index()?;
        let receiver = self.object_data(instance)?;
        let shape = receiver.exact_shape();
        let link = receiver.proto_link();
        let prototype = Value::direct_object(link.object_record_id()?);
        let data = self.object_data(prototype)?;
        let slot = self.shape_slot(data.shape(), self.lookup_atom("constructor")?)?;
        let constructor = self.heap_reads().property_get(data, slot.index())?;
        let index = self.constructor_function_index(constructor)?;
        let body = program.function_get(index as usize)?;
        if !body.kind.is_class_constructor()
            || body.source_span.map(|span| span.start) != Some(class)
        {
            return None;
        }
        let members = self.class_members(code, (register, shape, prototype));
        let layout = self.flat_layout(code, (register, shape, instance));
        Some(ClassProto {
            register,
            param,
            shape,
            link: link.bits(),
            holder: data.exact_shape().raw(),
            members,
            layout,
        })
    }

    /// The layout of the instance `instance` of `shape` in `register`, where it holds its values as a flat arena run and every
    /// cache site `code` makes of the register (its field reads and stores) holds `shape` as an own field, so a flat row of the
    /// register reads the slot the entry's shape gives (`ClassProto::layout`).
    fn flat_layout(
        &self,
        code: &[WideInstruction],
        (register, shape, instance): (Register, ShapeId, Value),
    ) -> Option<LayoutId> {
        let data = self.object_data(instance)?;
        let arena = data.plain_property_storage() == Some(PlainPropertyStorage::Arena);
        (arena && self.sites_hold_shape(code, register, shape)).then(|| data.layout_id())
    }

    /// Whether every cache site `code` makes of `register` holds `shape` as an own field.
    fn sites_hold_shape(&self, code: &[WideInstruction], register: Register, shape: ShapeId) -> bool {
        code.iter()
            .filter(|instruction| {
                let read = matches!(
                    instruction.field_lookup(),
                    Some(FieldLookup::Atom { base, .. }) if base.register_index() == Some(register)
                );
                read || instruction.field_store_register() == Some(register)
            })
            .all(|instruction| {
                let entry = self.field_cache_entry(instruction.cache_site_index());
                entry.receiver == shape.raw() && entry.holder == quench_runtime::vm::NO_FIELD_HOLDER
            })
    }

    /// The prototype's own data values of the names `code` reads of `register` that the instance's exact `shape` does not own.
    fn class_members(
        &self,
        code: &[WideInstruction],
        (register, shape, prototype): (Register, ShapeId, Value),
    ) -> Vec<(Atom, u64)> {
        code.iter()
            .filter_map(|instruction| match instruction.field_lookup()? {
                FieldLookup::Atom { atom, base, .. } if base.register_index() == Some(register) => {
                    Some(atom)
                }
                _ => None,
            })
            .filter(|atom| self.shape_slot(shape, *atom).is_none())
            .filter_map(|atom| Some((atom, self.own_data_bits(prototype, atom)?)))
            .collect()
    }
}
