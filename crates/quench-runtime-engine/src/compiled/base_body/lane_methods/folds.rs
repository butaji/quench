use super::*;

/// The facts of a program's sites that its code folds (`Vm::site_facts`).
pub(super) struct SiteFacts {
    pub(super) constructors: Vec<Option<Value>>,
    pub(super) presences: Vec<Option<quench_runtime::vm::in_presence::InPresence>>,
    pub(super) globals: Option<quench_runtime::vm::global_facts::GlobalReads>,
}

#[quench_macros::ext(CompiledBaseBodyFolds)]
impl Vm {
    /// The typed array kind each instruction of `region`'s loop observed its element record as (`dispatch_fast::typed_element_kind`),
    /// from the header of `function`'s view.
    #[cfg(feature = "jit")]
    fn typed_element_kinds(
        &self,
        function: u32,
        region: &LoopRegion,
    ) -> Vec<Option<quench_runtime::tier_surface::TypedArrayKind>> {
        self.programs
            .views_in_lane(self.active_program)
            .and_then(|views| views.get(function as usize))
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
            .map(|view| {
                (region.header as usize..=region.backedge as usize)
                    .map(|pc| crate::dispatch_fast::typed_element_kind(view, pc))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The facts of the program's sites the code folds, where it `folds`: the constructors its
    /// `instanceof` rows name, its membership tests, and its global names' accesses, which read the
    /// global object's slots under its layout.
    fn site_facts(
        &mut self,
        folds: bool,
        program: &ResidualProgram,
        function: u32,
        (code, parameters): (&[WideInstruction], &[Value]),
        body: &quench_runtime::bytecode::Function,
    ) -> SiteFacts {
        if !folds {
            return SiteFacts {
                constructors: Vec::new(),
                presences: Vec::new(),
                globals: None,
            };
        }
        SiteFacts {
            constructors: self.instanceof_constructors(program, code, parameters),
            presences: self.membership_facts(code),
            globals: Some(self.global_table(
                program,
                function,
                &super::super::osr_compile::loop_unit(body),
                GlobalTable::Base,
            )),
        }
    }

    /// The constructor the `instanceof` at `pc` names, with the fact the VM proved of it (`Vm::held_instanceof_fact`).
    #[cfg(feature = "jit")]
    fn instanceof_site_fact(
        &self,
        constructors: &[Option<Value>],
        pc: usize,
    ) -> Option<(Value, InstanceofFact)> {
        constructors
            .get(pc)
            .copied()
            .flatten()
            .and_then(|constructor| {
                self.held_instanceof_fact(constructor)
                    .map(|fact| (constructor, fact))
            })
    }

    /// Runs `build` with the hooks (`Known`) a body's rows reach the VM through, where the code `folds` `sites` and
    /// `classes` under `invalidation`: each hook is a closure over this VM, which lives for the body's build alone.
    #[cfg(feature = "jit")]
    fn with_fold_hooks<R>(
        &self,
        program: &ResidualProgram,
        folds: bool,
        sites: &SiteFacts,
        classes: &[ClassProto],
        invalidation: &Invalidation,
        build: impl FnOnce(Known<'_>) -> R,
    ) -> R {
        let reads = |site: u16| self.native_field_read_descriptors(site);
        let instanceofs = |pc: usize| self.instanceof_site_fact(&sites.constructors, pc);
        let adds = |site: u16, atom, chained| self.native_field_add(site, atom, chained);
        let names = |site: u16, atom| self.native_function_name(site, atom);
        let fields = |site: u16| self.field_cache_filled(site);
        build(Known {
            program,
            stitch: &self.programs.tiers().stitch,
            stores: folds.then(|| self.method_cache_atoms.bits()),
            reads: folds.then_some(&reads),
            adds: folds.then_some(&adds),
            names: folds.then_some(&names),
            invalidation: Some(invalidation.address()),
            constants: self.programs.constants(self.active_program),
            typeof_names: &self.typeof_names,
            instanceofs: folds.then_some(&instanceofs),
            presences: folds.then_some(sites.presences.as_slice()),
            fields: folds.then_some(&fields),
            globals: sites.globals.as_ref(),
            classes: if folds { classes } else { &[] },
            shapes: &[],
        })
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
                let register = super::super::region_facts::parameter_register(
                    body,
                    usize::from(entry.parameter),
                )?;
                let value = *parameters.get(usize::from(register))?;
                self.class_prototype_of(program, code, (register, value), entry.class)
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
        (register, instance): (Register, Value),
        class: u32,
    ) -> Option<ClassProto> {
        instance.direct_object_index()?;
        let receiver = self.object_data(instance)?;
        let shape = receiver.exact_shape();
        let link = receiver.proto_link();
        let prototype = Value::direct_object(link.object_record_id()?);
        let data = self.object_data(prototype)?;
        if !self.prototype_constructs_class(program, data, class) {
            return None;
        }
        Some(ClassProto {
            register,
            shape,
            link: link.bits(),
            holder: data.exact_shape(),
            members: self.instance_absent_members(code, (register, shape), prototype),
        })
    }

    /// Whether the prototype `data` holds a `constructor` that is a class constructor whose source span starts at `class`.
    fn prototype_constructs_class(
        &self,
        program: &ResidualProgram,
        data: &quench_runtime::tier_surface::Object,
        class: u32,
    ) -> bool {
        let Some(slot) = self
            .lookup_atom("constructor")
            .and_then(|atom| self.shape_slot(data.shape(), atom))
        else {
            return false;
        };
        let Some(constructor) = self.heap_reads().property_get(data, slot) else {
            return false;
        };
        let Some(quench_runtime::tier_surface::FunctionRecord {
            kind: quench_runtime::tier_surface::FunctionKind::User(_, index),
            ..
        }) = self.function_record(constructor)
        else {
            return false;
        };
        program.function_get(*index as usize).is_some_and(|body| {
            body.is_class_constructor && body.source_span.map(|span| span.start) == Some(class)
        })
    }

    /// The prototype's own data values of the names `code` reads of `register` that the instance of `shape` does not own:
    /// the members a class prototype holds for the body's reads of the instance.
    fn instance_absent_members(
        &self,
        code: &[WideInstruction],
        (register, shape): (Register, u32),
        prototype: Value,
    ) -> Vec<(Atom, u64)> {
        code.iter()
            .filter(|instruction| {
                instruction.op().immediate_role()
                    == quench_runtime::bytecode::ImmediateRole::FieldLookup
            })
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
