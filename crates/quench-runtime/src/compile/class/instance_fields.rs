//! The instance elements of a class constructor: the private brands, each field's define, and the
//! leading run of constant fields that a fresh receiver may already hold (`vm::preshaped_receiver`).

use super::*;
use crate::bytecode::OBJECT_FIELD_STORE;

impl FunctionCompiler<'_, '_> {
    /// The instance elements' initialization: private methods' brands, then each field's define
    /// in order. `fresh_receiver` where the receiver is the one the constructor's own [[Construct]]
    /// just allocated (a base class constructor's), which may hold the leading constant fields
    /// already (`vm::preshaped_receiver`): a run of two or more is then skipped where it does
    /// (`Op::ConstantFieldsHeld`).
    pub(in crate::compile) fn emit_instance_fields(
        &mut self,
        fields: &[ClassField<'_>],
        private_methods: &[Atom],
        fresh_receiver: bool,
    ) {
        if fields.is_empty() && private_methods.is_empty() {
            return;
        }
        let this = self.reg();
        self.emit(
            THIS_LOAD,
            this,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let home = self.instance_home_register(fields, private_methods);
        for atom in private_methods {
            self.emit(PRIVATE_NAME_MARK, Register::from_raw(0), this, home, atom.raw());
        }
        self.emit_field_run(fields, this, home, fresh_receiver);
    }

    /// The defines of `fields` on `this`, in order, with the constant-field skip of the leading run.
    fn emit_field_run(
        &mut self,
        fields: &[ClassField<'_>],
        this: Register,
        home: Register,
        fresh_receiver: bool,
    ) {
        // The leading run of fields whose defines evaluate no code (`bytecode::ConstantField`):
        // nothing before them observes the receiver, so its allocation may hold them already.
        let mut leading = true;
        self.bookkeeping.constant_fields.clear();
        // The skip over the run's first `PRESHAPED_FIELDS` defines, where it is taken: the jump to
        // patch, the first define's own cache site, which the test reads (`Op::ConstantFieldsHeld`),
        // and the PC after the last define it covers.
        let mut skip: Option<(usize, u16, u32)> = None;
        // A field's key, value and skip test are dead once its define runs.
        let temporaries = self.regs.next_reg;
        for (index, field) in fields.iter().enumerate() {
            self.regs.next_reg = temporaries;
            let next = fields.get(index + 1).copied();
            self.emit_instance_field(
                *field,
                next,
                this,
                home,
                fresh_receiver,
                &mut leading,
                &mut skip,
            );
        }
        self.regs.next_reg = temporaries;
        self.end_constant_skip(&mut skip);
    }

    /// Emits the defines of one instance field, `field` being `fields[index]`'s and `next` the
    /// field after it. The leading run of constant fields is tracked in `leading` and `skip`.
    fn emit_instance_field(
        &mut self,
        field: ClassField<'_>,
        next: Option<ClassField<'_>>,
        this: Register,
        home: Register,
        fresh_receiver: bool,
        leading: &mut bool,
        skip: &mut Option<(usize, u16, u32)>,
    ) {
        let span = class_field_span(field);
        let initializer = class_field_value(field);
        let Some((name, computed_key)) = self.instance_field_keys(field, span) else {
            return;
        };
        // Whether this field continues the run, decided before its code: a define of a plain
        // name with a constant (`leading_constant_field`).
        let constant = match name {
            Some(atom) if *leading && computed_key.is_none() => {
                self.leading_constant_field(field, atom)
            }
            _ => None,
        };
        if constant.is_none() {
            *leading = false;
            self.end_constant_skip(skip);
        } else if self.bookkeeping.constant_fields.is_empty() && fresh_receiver {
            *skip = self.open_constant_skip(this, next);
        }
        let value = self.instance_field_value(field, span, initializer, this);
        if self.define_field_element(field, name, computed_key, value, this, home, constant, skip) {
            return;
        }
        *leading = false;
        self.end_constant_skip(skip);
    }

    /// The register holding the private home object, where the instance elements read it (an
    /// element that is private, or a private method's brand); `0` where none reads it.
    fn instance_home_register(
        &mut self,
        fields: &[ClassField<'_>],
        private_methods: &[Atom],
    ) -> Register {
        let private_field = |field: &ClassField<'_>| {
            matches!(
                field,
                ClassField::Property(field)
                    if matches!(&field.key, PropertyKey::PrivateIdentifier(_))
            )
        };
        // Only private elements read the private home object.
        if private_methods.is_empty() && !fields.iter().any(private_field) {
            Register::from_raw(0)
        } else {
            let home_atom = self
                .supers
                .home_atom
                .expect("class constructor carries its private home object");
            let home_name = self.owner.atoms[home_atom.index()].to_string();
            self.load_name(&home_name)
        }
    }

    /// The atom naming a field's storage (`None` for a computed key, whose name is evaluated),
    /// and the register holding its computed key. `None` where the key is unsupported, which is
    /// rejected here.
    fn instance_field_keys(
        &mut self,
        field: ClassField<'_>,
        span: Span,
    ) -> Option<(Option<Atom>, Option<Register>)> {
        let backing = match field {
            ClassField::AutoAccessor { backing, .. } => Some(backing),
            ClassField::Property(_) => None,
        };
        let computed_key = match field {
            ClassField::Property(field) if field.computed => {
                Some(self.load_name(&computed_field_key_name(span.start)))
            }
            ClassField::Property(field) => self.unit_key(&field.key),
            ClassField::AutoAccessor { .. } => None,
        };
        let name = match field {
            ClassField::Property(field) if computed_key.is_none() => {
                match class_field_storage_name(self.owner, &field.key) {
                    Some(name) => Some(self.owner.atom(&name)),
                    None => {
                        self.owner.reject(span, CLASS_FIELD_KEY_UNSUPPORTED);
                        return None;
                    }
                }
            }
            _ => backing,
        };
        Some((name, computed_key))
    }

    /// The value a field's define stores: its initializer evaluated in the constructor where it
    /// inlines, else the initializer function's result, else `undefined`.
    fn instance_field_value(
        &mut self,
        field: ClassField<'_>,
        span: Span,
        initializer: Option<&Expression<'_>>,
        this: Register,
    ) -> Register {
        let value = if let Some(initializer) = initializer.filter(|initializer| {
            observes_nothing(initializer) || self.initializer_inlines(initializer)
        }) {
            // Evaluating it here, in the constructor, is evaluating it in its initializer.
            self.expression(initializer)
        } else if initializer.is_some() {
            let atom = self.owner.atom(&class_field_initializer_name(span.start));
            let callee = self.load_atom(atom);
            let value = self.reg();
            self.emit(CALL_INVOKE, value, callee, this, 0);
            value
        } else {
            self.literal(Constant::Undefined)
        };
        self.set_class_field_function_name(field, value);
        value
    }

    /// Emits the define of one class field stored in `value` on `this` (an instance, or the
    /// constructor for a static field, with `home` the private home). Returns `true` where the
    /// field extends the leading run of constant fields, whose define ends the loop iteration.
    pub(super) fn define_field_element(
        &mut self,
        field: ClassField<'_>,
        name: Option<Atom>,
        computed_key: Option<Register>,
        value: Register,
        this: Register,
        home: Register,
        constant: Option<crate::bytecode::ConstantField>,
        skip: &mut Option<(usize, u16, u32)>,
    ) -> bool {
        let private = matches!(
            field,
            ClassField::Property(field)
                if matches!(&field.key, PropertyKey::PrivateIdentifier(_))
        );
        if private {
            let field_atom = name.unwrap();
            self.emit(PRIVATE_FIELD_DEFINE, value, this, home, field_atom.raw());
        } else if let Some(key) = computed_key {
            self.emit(COMPUTED_FIELD_DEFINE, value, this, key, 0);
        } else if matches!(field, ClassField::AutoAccessor { .. }) {
            let field_atom = name.unwrap();
            let cache = self.owner.cache_site();
            self.emit(
                OBJECT_FIELD_STORE,
                value,
                this,
                Register::from_raw(cache),
                field_atom.raw(),
            );
        } else {
            return self.define_plain_field(name.unwrap(), value, this, constant, skip);
        }
        false
    }

    /// Emits the `DefineField` of a plain instance field, recording it in the leading run of
    /// constant fields where `constant` is set. Returns `true` where it extends that run.
    fn define_plain_field(
        &mut self,
        field_atom: Atom,
        value: Register,
        this: Register,
        constant: Option<crate::bytecode::ConstantField>,
        skip: &mut Option<(usize, u16, u32)>,
    ) -> bool {
        // The run's first define takes the site its skip's test reads.
        let cache = match *skip {
            Some((_, site, _))
                if constant.is_some() && self.bookkeeping.constant_fields.is_empty() =>
            {
                site
            }
            _ => self.owner.cache_site(),
        };
        self.emit(
            Op::DefineField,
            value,
            this,
            Register::from_raw(cache),
            field_atom.raw(),
        );
        let Some(constant) = constant else {
            return false;
        };
        self.bookkeeping.constant_fields.push(constant);
        if let Some((_, _, end)) = skip.as_mut() {
            *end = self.code.len() as u32;
        }
        if self.bookkeeping.constant_fields.len() == crate::bytecode::PRESHAPED_FIELDS {
            // A receiver holds no more of the run than this (`vm::preshaped_receiver`).
            self.end_constant_skip(skip);
        }
        true
    }

    /// The skip over a run of constant fields that starts at the field being emitted, whose next
    /// field is `next`, emitted before the field's code where the next may extend the run (a run
    /// of one would not repay the test): the test of the receiver in `this`
    /// (`Op::ConstantFieldsHeld`) through a cache site reserved for the run's first define, and
    /// the jump past the run, patched where the run ends (`end_constant_skip`). `None` where no
    /// unique site is left, whose shared entries would prove nothing of this run.
    fn open_constant_skip(
        &mut self,
        this: Register,
        next: Option<ClassField<'_>>,
    ) -> Option<(usize, u16, u32)> {
        if !next.is_some_and(may_extend_constant_run) {
            return None;
        }
        let site = self.owner.cache_site();
        if site == crate::bytecode::SHARED_UNCACHED_SITE {
            return None;
        }
        let held = self.reg();
        self.emit(Op::ConstantFieldsHeld, held, this, Register::from_raw(site), 0);
        let jump = self.emit(
            Op::JumpTrue,
            held,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        Some((jump, site, 0))
    }

    /// Ends the skip over the run of constant fields, if one is open: its jump lands after the
    /// last define the run's test covers.
    fn end_constant_skip(&mut self, skip: &mut Option<(usize, u16, u32)>) {
        if let Some((jump, _, end)) = skip.take() {
            self.patch_instruction(jump, end);
        }
    }

    /// The `ConstantField` a field whose `DefineField` of `atom` the run of leading constant
    /// fields has reached adds to it: a public, non-computed, undecorated property whose key
    /// is neither `__proto__` nor a numeric string and not already in the run, whose
    /// initializer is absent (`undefined`) or folds to a primitive constant other than a
    /// BigInt or a string with lone surrogates (`binding_time::expression`). Evaluating such an
    /// initializer runs no code and its define (CreateDataPropertyOrThrow on the fresh,
    /// extensible receiver) can neither fail nor run code; `None` ends the run.
    fn leading_constant_field(
        &mut self,
        field: ClassField<'_>,
        atom: Atom,
    ) -> Option<crate::bytecode::ConstantField> {
        use crate::bytecode::ConstantField;
        plain_named_property(field)?;
        let key = &self.owner.atoms[atom.index()];
        if key == "__proto__"
            || numeric_like_key(key)
            || self
                .bookkeeping
                .constant_fields
                .iter()
                .any(|constant| constant.atom == atom)
        {
            return None;
        }
        let value = self.field_constant(field)?;
        Some(ConstantField { atom, value })
    }

    /// The constant a field's initializer is (`undefined` when it has none), or None when the
    /// initializer is not a constant the field can hold.
    fn field_constant(&mut self, field: ClassField<'_>) -> Option<crate::bytecode::FieldConstant> {
        use crate::bytecode::FieldConstant;
        let Some(initializer) = class_field_value(field) else {
            return Some(FieldConstant::Undefined);
        };
        Some(match super::binding_time::expression(initializer)? {
            Constant::Undefined => FieldConstant::Undefined,
            Constant::Null => FieldConstant::Null,
            Constant::Boolean(value) => FieldConstant::Boolean(value),
            Constant::Number(value) => FieldConstant::Number(value),
            Constant::String(text) => FieldConstant::String(self.owner.atom(&text)),
            _ => return None,
        })
    }
}

/// `field` when it is a public, non-computed, undecorated instance property of a plain key
/// (an identifier or a string), the syntax a leading constant field has.
fn plain_named_property<'a>(field: ClassField<'a>) -> Option<&'a PropertyDefinition<'a>> {
    let ClassField::Property(property) = field else {
        return None;
    };
    (!property.computed
        && !property.r#static
        && property.decorators.is_empty()
        && matches!(
            property.key,
            PropertyKey::StaticIdentifier(_) | PropertyKey::StringLiteral(_)
        ))
    .then_some(property)
}

/// Whether `field` may extend a run of leading constant fields (`leading_constant_field`), judged
/// by its syntax alone: a `plain_named_property` whose initializer is absent or folds to a
/// constant. Only whether the run's skip is emitted rests on it; what the run holds is
/// `leading_constant_field`'s, as each field is reached.
fn may_extend_constant_run(field: ClassField<'_>) -> bool {
    plain_named_property(field).is_some_and(|property| {
        property
            .value
            .as_ref()
            .is_none_or(|value| binding_time::expression(value).is_some())
    })
}
