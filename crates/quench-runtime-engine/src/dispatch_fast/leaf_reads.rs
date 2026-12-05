//! Leaf reads: the read arguments, field hits and leaf read plans of a memoized read.

use super::*;

/// Passed arguments stay in the call window; missing parameters read as absent.
#[derive(Clone, Copy)]
pub(super) struct ReadArguments {
    pub(super) registers: Registers,
    pub(super) base: u16,
    pub(super) passed: u16,
}

impl ReadArguments {
    /// A call that passes nothing, as `[[Get]]` calls a getter: `get` reads no register.
    const NONE: Self = Self {
        registers: Registers(std::ptr::null_mut()),
        base: 0,
        passed: 0,
    };

    #[inline(always)]
    pub(super) fn get(self, parameter: u16) -> Option<Value> {
        (parameter < self.passed).then(|| self.registers.get(self.base + parameter))
    }

    /// The arguments a body of `params` parameters passes on in order.
    #[inline(always)]
    pub(super) fn within(self, params: u16) -> Self {
        Self {
            passed: self.passed.min(params),
            ..self
        }
    }
}

/// The hit a field record of a read body answers with: its quickened primary entry, own or
/// held by a record prototype (`own_formed_handler`, `lane_get_field_holder`). Each hit is
/// its cache's own validated read, whatever the record's state when it runs.
#[derive(Clone, Copy)]
pub(super) enum FieldHit {
    Own(u16),
    Holder(u16),
}

impl FieldHit {
    /// The hit `record`'s quickened handler names; `None` for any other record state.
    #[inline(always)]
    pub(super) fn of(record: &LaneInstruction) -> Option<Self> {
        let handler = record.handler;
        if own_bound_handlers().contains(&handler) || math_field_call_handlers().contains(&handler)
        {
            Some(Self::Own(record.c))
        } else if handler == generated_row!(FIELD_LEAF_READ, ACC_NONE, HELD_SITE_THIS) as *const ()
            || handler == generated_row!(FIELD_LEAF_READ, ACC_NONE, HELD_SITE_REGISTER) as *const ()
        {
            Some(Self::Holder(record.c))
        } else {
            None
        }
    }

    /// The hit on `object`; `None` for a miss.
    #[inline(always)]
    pub(super) fn run(self, vm: &mut Vm, code: &ResidualProgram, object: Value) -> Option<Value> {
        match self {
            Self::Own(cache) => vm.primary_own_field_hit(code, object, cache),
            Self::Holder(cache) => vm.primary_record_holder_field_hit(code, object, cache),
        }
    }
}

/// The read a `CallEntry::reads` body answers with, by the state its records quickened to.
#[derive(Clone, Copy)]
pub(super) enum LeafRead {
    /// Its returning `GetField` (`returning_miss` of `kind`) on the object `base` names: the
    /// kind's hit (`returning_field_hit`), or for a holder a record prototype's method read
    /// with no call.
    Field { base: u16, kind: u8, cache: u16 },
    /// Its nested own read (`nested_own_field_hit`) of field site `site`.
    Nested { site: u32 },
    /// Its field record's hit, then the dense element the parameter `index` names.
    Element {
        base: u16,
        field: FieldHit,
        index: u16,
    },
    /// Its returning private field read (`RETURNING_FIELD_PRIVATE`) of `atom` at its record
    /// `site`, under the home the callee's environment `environment` finds.
    Private {
        base: u16,
        atom: quench_runtime::bytecode::Atom,
        site: usize,
        environment: Value,
        function: u32,
    },
}

impl LeafRead {
    /// The read `target`'s records answer with now; `None` for a record state no read hits.
    ///
    /// # Safety
    /// `target` is a `CallEntry::reads` target of the running program, whose view holds its
    /// returning record first and, for an element read, its `GetIndex` record after it.
    #[inline(always)]
    pub(super) unsafe fn of(target: &ScriptCallTarget) -> Option<Self> {
        // SAFETY: the program store keeps a derived view alive with its program.
        let entry = unsafe { &*(*target.view).records() };
        if target.entry == CallEntry::ReadsElement {
            // SAFETY: as the function's contract.
            let element = unsafe { &*(*target.view).records().add(1) };
            return Some(Self::Element {
                base: entry.b,
                field: FieldHit::of(entry)?,
                index: element.c,
            });
        }
        let handler = entry.handler;
        if handler
            == returning_row_of!(
                quench_runtime::bytecode::FIELD_READ,
                RETURNING_FIELD_NESTED,
                NOT_LEAF
            ) as *const ()
        {
            return Some(Self::Nested { site: entry.imm() });
        }
        if handler
            == returning_row_of!(
                quench_runtime::bytecode::FIELD_READ,
                RETURNING_FIELD_PRIVATE,
                NOT_LEAF
            ) as *const ()
        {
            return Some(Self::Private {
                base: entry.b,
                atom: entry.imm(),
                site: std::ptr::from_ref(entry).addr(),
                environment: target.env,
                function: target.function,
            });
        }
        let kind = if handler
            == returning_row_of!(
                quench_runtime::bytecode::FIELD_READ,
                RETURNING_FIELD_POLYMORPHIC,
                NOT_LEAF
            ) as *const ()
        {
            RETURNING_FIELD_POLYMORPHIC
        } else if returning_own_row(handler)
            || handler
                == returning_row_of!(
                    quench_runtime::bytecode::FIELD_READ,
                    RETURNING_FIELD_OWN,
                    NOT_LEAF
                ) as *const ()
        {
            RETURNING_FIELD_OWN
        } else if handler
            == returning_row_of!(
                quench_runtime::bytecode::FIELD_READ,
                RETURNING_FIELD_HOLDER,
                NOT_LEAF
            ) as *const ()
        {
            RETURNING_FIELD_HOLDER
        } else if handler
            == returning_row_of!(
                quench_runtime::bytecode::FIELD_READ,
                RETURNING_FIELD_INHERITED,
                NOT_LEAF
            ) as *const ()
        {
            RETURNING_FIELD_INHERITED
        } else {
            return None;
        };
        Some(Self::Field {
            base: entry.b,
            kind,
            cache: entry.c,
        })
    }

    /// The read's value for a call passing `arguments` on `this`; `None` for a miss.
    #[inline(always)]
    pub(super) fn run(
        self,
        vm: &mut Vm,
        code: &ResidualProgram,
        arguments: ReadArguments,
        this: Value,
    ) -> Option<Value> {
        let base = |base: u16| {
            read_base_in_lane(quench_runtime::bytecode::FieldBase(base), arguments, this)
        };
        match self {
            Self::Element {
                base: field_base,
                field,
                index,
            } => {
                let array = field.run(vm, code, base(field_base)?)?;
                vm.direct_dense_element(array, arguments.get(index)?)
            }
            Self::Nested { site } => {
                // SAFETY: a nested record of the running program names its site.
                let site = unsafe { code.field_sites.get_unchecked(site as usize) };
                nested_own_field_hit(
                    vm,
                    code,
                    site,
                    read_base_in_lane(site.base, arguments, this)?,
                )
            }
            // The callee runs frameless, capturing from its closure's environment.
            Self::Private {
                base: field_base,
                atom,
                site,
                environment,
                function,
            } => vm.site_private_field(
                code,
                site,
                (environment, function, false),
                base(field_base)?,
                atom,
            ),
            Self::Field {
                base: field_base,
                kind,
                cache,
            } => {
                let object = base(field_base)?;
                match kind {
                    RETURNING_FIELD_POLYMORPHIC => {
                        returning_field_hit::<RETURNING_FIELD_POLYMORPHIC>(vm, code, object, cache)
                    }
                    RETURNING_FIELD_OWN => {
                        returning_field_hit::<RETURNING_FIELD_OWN>(vm, code, object, cache)
                    }
                    // A record prototype's method, read with no call; any other declines the
                    // read, and the activation's own record reads it.
                    RETURNING_FIELD_HOLDER => {
                        vm.primary_record_holder_field_hit(code, object, cache)
                    }
                    _ => returning_field_hit::<RETURNING_FIELD_INHERITED>(vm, code, object, cache),
                }
            }
        }
    }
}

/// A `CallEntry::ForwardsRead` body's reads: the field of `this` or a parameter it reads,
/// then the method of that field's value it calls.
#[derive(Clone, Copy)]
pub(super) struct ForwardRead {
    pub(super) base: u16,
    pub(super) field: FieldHit,
    pub(super) method: FieldHit,
}

impl ForwardRead {
    /// The reads `target`'s records answer with now; `None` for a record state no read hits.
    ///
    /// # Safety
    /// `target` is a `CallEntry::ForwardsRead` target of the running program, whose view
    /// holds its method read after its field read.
    #[inline(always)]
    pub(super) unsafe fn of(target: &ScriptCallTarget) -> Option<Self> {
        // SAFETY: the program store keeps a derived view alive with its program.
        let (field, method) = unsafe {
            let records = (*target.view).records();
            (&*records, &*records.add(1))
        };
        Some(Self {
            base: field.b,
            field: FieldHit::of(field)?,
            method: FieldHit::of(method)?,
        })
    }

    /// The method the body calls and its receiver, for a call passing `arguments` on `this`.
    #[inline(always)]
    pub(super) fn method(
        self,
        vm: &mut Vm,
        code: &ResidualProgram,
        arguments: ReadArguments,
        this: Value,
    ) -> Option<(Value, Value)> {
        let base = read_base_in_lane(
            quench_runtime::bytecode::FieldBase(self.base),
            arguments,
            this,
        )?;
        let receiver = self.field.run(vm, code, base)?;
        Some((self.method.run(vm, code, receiver)?, receiver))
    }
}
