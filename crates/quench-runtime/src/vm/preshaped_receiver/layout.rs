//! Deriving a base class constructor's constant layout: the leading fields its body defines first
//! with constants (or its declared layout), laid over a template shape as a memo entry.
use super::*;
use crate::bytecode::{FieldConstant, Function, ResidualProgram};

/// One leading field of a layout: how it is named, its constant, and the slot type its declaration
/// seeds (`None` when the declaration seeds nothing).
type LayoutField = (LayoutName, FieldConstant, Option<crate::typed_ir::Type>);

/// How a layout names a field: by the atom its defines name, or (a declared layout) by its text.
enum LayoutName {
    Atom(Atom),
    Text(Box<str>),
}

impl Vm {
    /// The memo entry of a construction by `constructor` from shape `start`: the constant
    /// layout of the base class whose constructor it is (`Function::constant_fields`, at most
    /// `PRESHAPED_FIELDS` of them: a prefix of the leading run is one too), else its program's
    /// declared layout, the shapes its names step through created (as its defines would create
    /// them) and each new slot seeded from the field's declared type, as the define that creates
    /// it seeds it (`define_field_cached`).
    #[cold]
    #[inline(never)]
    pub(super) fn derive_preshaped_receiver(
        &mut self,
        constructor: Value,
        start: u32,
    ) -> PreshapedReceiver {
        let none = PreshapedReceiver::none(constructor, start);
        let Some(FunctionRecord {
            kind: FunctionKind::User(program_id, id),
            ..
        }) = self.core.heap.function(constructor)
        else {
            return none;
        };
        let (program_id, id) = (*program_id, *id);
        if self.shape_is_dictionary(start)
            || self.shape_state.shapes[start as usize].storage_len() != 0
        {
            return none;
        }
        let fields = {
            let Some(program) = self.program_state.programs.residual(program_id) else {
                return none;
            };
            let Some(body) = program.function_get(id as usize) else {
                return none;
            };
            constant_layout_fields(program, body)
        };
        let Some(fields) = fields else {
            return none;
        };
        self.preshaped_layout(none, fields).unwrap_or(none)
    }

    /// The entry of `fields` laid over `none`, field by field along the shapes they reach, or
    /// `None` where the layout is not one a receiver can take (a repeated or private name, a
    /// shape that is not the next slot's, dictionary storage).
    fn preshaped_layout(
        &mut self,
        none: PreshapedReceiver,
        fields: Vec<LayoutField>,
    ) -> Option<PreshapedReceiver> {
        let mut entry = none;
        let mut shape = none.shape;
        for (slot, (name, value, seed)) in fields.into_iter().enumerate() {
            let atom = match name {
                LayoutName::Atom(atom) => atom,
                LayoutName::Text(name) => self.intern_atom(&name),
            };
            if entry.atoms[..slot].contains(&atom) || self.is_private_name(atom) {
                return None;
            }
            shape = self.transition_shape(shape, atom);
            if self.shape_is_dictionary(shape)
                || self.shape_state.shapes[shape as usize].storage_len() != slot + 1
            {
                return None;
            }
            let initial = self.field_constant_value(value);
            if let Some(ty) = seed {
                self.core.heap.seed_declared_slot(shape, slot, ty, initial);
            }
            entry.atoms[slot] = atom;
            entry.shapes[slot] = shape;
            entry.values[slot] = initial;
            entry.len = slot as u8 + 1;
        }
        entry.shape = shape;
        Some(entry)
    }

    /// The value constant field value `value` stands for; a string's is its atom's string, which
    /// the VM keeps for a program atom (`atom_string`).
    fn field_constant_value(&mut self, value: FieldConstant) -> Value {
        match value {
            FieldConstant::Undefined => Value::UNDEFINED,
            FieldConstant::Null => Value::NULL,
            FieldConstant::Boolean(true) => Value::TRUE,
            FieldConstant::Boolean(false) => Value::FALSE,
            FieldConstant::Number(number) => Value::number(number),
            FieldConstant::String(atom) => self.atom_string(atom),
        }
    }
}

/// The layout a constructor's body makes, from its constant fields or else its declared layout;
/// `None` where the body is not a base class constructor or names no layout.
fn constant_layout_fields(program: &ResidualProgram, body: &Function) -> Option<Vec<LayoutField>> {
    // A derived constructor binds no receiver of its own; its base's construction makes it.
    if !body.is_class_constructor || body.derived_constructor {
        return None;
    }
    let class_start = body.source_span.map(|span| span.start);
    if body.constant_fields.is_empty() {
        declared_layout_fields(program, class_start)
    } else {
        constant_field_layout(program, body, class_start)
    }
}

/// The layout of a class whose leading fields are constant fields: the first `PRESHAPED_FIELDS`
/// of them, as long as each names a program atom and a string constant the program holds.
fn constant_field_layout(
    program: &ResidualProgram,
    body: &Function,
    class_start: Option<u32>,
) -> Option<Vec<LayoutField>> {
    let mut fields = Vec::with_capacity(body.constant_fields.len().min(PRESHAPED_FIELDS));
    for field in body.constant_fields.iter().take(PRESHAPED_FIELDS) {
        // A program's atom ids are the VM's: the defines name these very atoms.
        let name = program.atoms.get(field.atom as usize)?;
        if let FieldConstant::String(text) = field.value
            && program.atoms.get(text as usize).is_none()
        {
            return None;
        }
        let seed = declared_seed(program, class_start, name);
        fields.push((LayoutName::Atom(field.atom), field.value, seed));
    }
    Some(fields)
}

/// The layout of a class whose declared layout names its leading fields: each named field starts
/// undefined. Only a non-empty layout of at most `PRESHAPED_FIELDS` names is one.
fn declared_layout_fields(
    program: &ResidualProgram,
    class_start: Option<u32>,
) -> Option<Vec<LayoutField>> {
    let names = program
        .declared_types
        .as_deref()?
        .declared_layout(class_start?)?;
    if names.is_empty() || names.len() > PRESHAPED_FIELDS {
        return None;
    }
    Some(
        names
            .iter()
            .map(|name| {
                let seed = declared_seed(program, class_start, &**name);
                (
                    LayoutName::Text(name.clone()),
                    FieldConstant::Undefined,
                    seed,
                )
            })
            .collect(),
    )
}

/// The slot type seed of the field `name` of the class starting at `class_start`, as its
/// declaration gives it.
fn declared_seed(
    program: &ResidualProgram,
    class_start: Option<u32>,
    name: &str,
) -> Option<crate::typed_ir::Type> {
    declared_slot_seed(
        program
            .declared_types
            .as_deref()
            .zip(class_start)
            .and_then(|(declared, class)| declared.declared_field(class, name)),
    )
}

/// The slot type seed of a field declared with language bits `bits`, as `declared_field_type`
/// derives it: `None` for no declaration, an open or empty set, or a set whose slot class is
/// `SlotType::Tagged`. // AUDIT(TOD-2540 #41) open work order (do it, then delete this comment; never delete it unfixed): Key the slot seed by atom and slot at compile time and delete this copy; use the single declared_field_type path.
fn declared_slot_seed(bits: Option<u16>) -> Option<crate::typed_ir::Type> {
    let bits = bits?;
    if bits == crate::typed_ir::ANY_LANGUAGES || bits == crate::typed_ir::Languages::EMPTY.bits() {
        return None;
    }
    let ty = crate::typed_ir::Type::languages(bits);
    (crate::typed_ir::SlotType::from_type(ty) != crate::typed_ir::SlotType::Tagged).then_some(ty)
}
