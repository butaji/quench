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
    pub(super) const NONE: Self = Self {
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

/// Whether a quickened field record hits directly on the receiver (`Own`) or on a prototype (`Holder`).
#[derive(Clone, Copy)]
pub(super) enum FieldOrigin {
    Own,
    Holder,
}

/// The hit a field record of a read body answers with: its quickened primary entry, own or
/// held by a record prototype (`own_bound_handlers`, `lane_get_field_holder`). Each hit is
/// its cache's own validated read, whatever the record's state when it runs.
#[derive(Clone, Copy)]
pub(super) enum FieldHit {
    Own(u16),
    Holder(u16),
}

impl FieldHit {
    /// Classifies `kind` as an own, holder, or other read row (`RowKind`).
    #[inline(always)]
    pub(super) fn classify(kind: RowKind) -> Option<FieldOrigin> {
        if own_bound_handlers().iter().any(|row| row.kind() == kind)
            || math_field_call_handlers()
                .iter()
                .any(|row| row.kind() == kind)
        {
            Some(FieldOrigin::Own)
        } else if kind == lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HELD_SITE_THIS).kind()
            || kind
                == lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HELD_SITE_REGISTER).kind()
        {
            Some(FieldOrigin::Holder)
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

/// Classifies `target`'s `view` records into `LeafReadClass` (`LeafReadClass::None` when unquickened).
pub(super) fn classify_target_leaf(entry: CallEntry, view: *const LaneView) -> LeafReadClass {
    if view.is_null() {
        return LeafReadClass::None;
    }
    // SAFETY: the program store keeps a derived view alive with its program.
    let records = unsafe { (*view).records() };
    let first = unsafe { record_kind(records, records) };
    match entry {
        CallEntry::Reads => classify_returning_record(first),
        CallEntry::ReadsElement => match FieldHit::classify(first) {
            Some(FieldOrigin::Own) => LeafReadClass::ElementOwn,
            Some(FieldOrigin::Holder) => LeafReadClass::ElementHolder,
            None => LeafReadClass::None,
        },
        CallEntry::ForwardsRead => {
            classify_forward_records(first, unsafe { record_kind(records, records.add(1)) })
        }
        _ => LeafReadClass::None,
    }
}

fn classify_forward_records(field: RowKind, method: RowKind) -> LeafReadClass {
    match (FieldHit::classify(field), FieldHit::classify(method)) {
        (Some(FieldOrigin::Own), Some(FieldOrigin::Own)) => LeafReadClass::ForwardOwnOwn,
        (Some(FieldOrigin::Own), Some(FieldOrigin::Holder)) => LeafReadClass::ForwardOwnHolder,
        (Some(FieldOrigin::Holder), Some(FieldOrigin::Own)) => LeafReadClass::ForwardHolderOwn,
        (Some(FieldOrigin::Holder), Some(FieldOrigin::Holder)) => LeafReadClass::ForwardHolderHolder,
        _ => LeafReadClass::None,
    }
}

/// Refreshes `target`'s cached `LeafReadClass` in `vm.lane_stack` once after its callee record quickens.
#[cold]
#[inline(never)]
pub(super) fn refresh_leaf_class(vm: &mut Vm, target: &ScriptCallTarget) -> LeafReadClass {
    let class = classify_target_leaf(target.entry, target.view);
    if class != LeafReadClass::None {
        vm.lane_stack
            .resolved
            .script_targets
            .set_leaf_class(target.callee, vm.lane_stack.admission, class);
    }
    class
}

/// Clears `callee`'s cached `LeafReadClass` so the next call re-classifies once after requickening.
#[cold]
#[inline(never)]
pub(super) fn clear_leaf_class(vm: &mut Vm, callee: Value) {
    vm.lane_stack
        .resolved
        .script_targets
        .set_leaf_class(callee, vm.lane_stack.admission, LeafReadClass::None);
}

impl LeafRead {
    /// The read `target`'s records answer with, using its cached `LeafReadClass` or classifying once.
    ///
    /// # Safety
    /// `target` is a `CallEntry::reads` target of the running program, whose view holds its
    /// returning record first and, for an element read, its `GetIndex` record after it.
    #[inline(always)]
    pub(super) unsafe fn of(vm: &mut Vm, target: &ScriptCallTarget) -> Option<Self> {
        let class = match target.leaf_class() {
            LeafReadClass::None => refresh_leaf_class(vm, target),
            cached => cached,
        };
        unsafe { Self::of_class(target, class) }
    }

    #[inline(always)]
    unsafe fn of_class(target: &ScriptCallTarget, class: LeafReadClass) -> Option<Self> {
        // SAFETY: the program store keeps a derived view alive with its program.
        let records = unsafe { (*target.view).records() };
        let entry = unsafe { &*records };
        if let Some(kind) = returning_kind(class) {
            return Some(Self::Field {
                base: entry.b,
                kind,
                cache_site: entry.c,
            });
        }
        match class {
            LeafReadClass::FieldNested => Some(Self::Nested { site: entry.imm() }),
            LeafReadClass::FieldPrivate => Some(Self::Private {
                base: entry.b,
                atom: entry.imm(),
                site: std::ptr::from_ref(entry).addr(),
                environment: target.env,
                function: target.function,
            }),
            LeafReadClass::ElementOwn | LeafReadClass::ElementHolder => {
                // SAFETY: `ReadsElement` views hold their `GetIndex` record immediately after entry.
                let element = unsafe { &*records.add(1) };
                let field = if class == LeafReadClass::ElementOwn {
                    FieldHit::Own(entry.c)
                } else {
                    FieldHit::Holder(entry.c)
                };
                Some(Self::Element {
                    base: entry.b,
                    field,
                    index: element.c,
                })
            }
            _ => None,
        }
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
            } => element_read(vm, code, field, base(field_base)?, index, arguments),
            Self::Nested { site } => nested_read(vm, code, site, arguments, this),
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
                cache_site,
            } => field_read(vm, code, base(field_base)?, kind, cache_site),
        }
    }
}

#[inline]
const fn returning_kind(class: LeafReadClass) -> Option<u8> {
    match class {
        LeafReadClass::FieldOwn => Some(RETURNING_FIELD_OWN),
        LeafReadClass::FieldPolymorphic => Some(RETURNING_FIELD_POLYMORPHIC),
        LeafReadClass::FieldHolder => Some(RETURNING_FIELD_HOLDER),
        LeafReadClass::FieldInherited => Some(RETURNING_FIELD_INHERITED),
        _ => None,
    }
}

/// Classifies a returning field read row kind (`CallEntry::Reads`) into its `LeafReadClass`.
fn classify_returning_record(kind: RowKind) -> LeafReadClass {
    if returning_own_row(kind) {
        return LeafReadClass::FieldOwn;
    }
    macro_rules! returning_kind {
        ($variant:expr) => {
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, $variant, NOT_LEAF).kind()
        };
    }
    match kind {
        k if k == returning_kind!(RETURNING_FIELD_NESTED) => LeafReadClass::FieldNested,
        k if k == returning_kind!(RETURNING_FIELD_PRIVATE) => LeafReadClass::FieldPrivate,
        k if k == returning_kind!(RETURNING_FIELD_POLYMORPHIC) => LeafReadClass::FieldPolymorphic,
        k if k == returning_kind!(RETURNING_FIELD_OWN) => LeafReadClass::FieldOwn,
        k if k == returning_kind!(RETURNING_FIELD_HOLDER) => LeafReadClass::FieldHolder,
        k if k == returning_kind!(RETURNING_FIELD_INHERITED) => LeafReadClass::FieldInherited,
        _ => LeafReadClass::None,
    }
}

/// The dense element a parameter `index` names, of the array `field` reads from `object`.
#[inline(always)]
fn element_read(
    vm: &mut Vm,
    code: &ResidualProgram,
    field: FieldHit,
    object: Value,
    index: u16,
    arguments: ReadArguments,
) -> Option<Value> {
    let array = field.run(vm, code, object)?;
    vm.direct_dense_element(array, arguments.get(index)?)
}

/// The nested own read of field site `site` of the running program.
#[inline(always)]
fn nested_read(
    vm: &mut Vm,
    code: &ResidualProgram,
    site: u32,
    arguments: ReadArguments,
    this: Value,
) -> Option<Value> {
    // SAFETY: a nested record of the running program names its site.
    let site = unsafe { code.field_sites.get_unchecked(site as usize) };
    nested_own_field_hit(
        vm,
        code,
        site,
        read_base_in_lane(site.base, arguments, this)?,
    )
}

/// The returning field read of `kind` on `object`, with its cache.
#[inline(always)]
fn field_read(
    vm: &mut Vm,
    code: &ResidualProgram,
    object: Value,
    kind: u8,
    cache: u16,
) -> Option<Value> {
    match kind {
        RETURNING_FIELD_POLYMORPHIC => {
            returning_field_hit::<RETURNING_FIELD_POLYMORPHIC>(vm, code, object, cache)
        }
        RETURNING_FIELD_OWN => returning_field_hit::<RETURNING_FIELD_OWN>(vm, code, object, cache),
        // A record prototype's method, read with no call; any other declines the
        // read, and the activation's own record reads it.
        RETURNING_FIELD_HOLDER => vm.primary_record_holder_field_hit(code, object, cache),
        _ => returning_field_hit::<RETURNING_FIELD_INHERITED>(vm, code, object, cache),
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
    /// The reads `target`'s records answer with, dispatching on its cached `LeafReadClass`.
    ///
    /// # Safety
    /// `target` is a `CallEntry::ForwardsRead` target of the running program, whose view
    /// holds its method read after its field read.
    #[inline(always)]
    pub(super) unsafe fn of(vm: &mut Vm, target: &ScriptCallTarget) -> Option<Self> {
        let class = match target.leaf_class() {
            LeafReadClass::None => refresh_leaf_class(vm, target),
            cached => cached,
        };
        // SAFETY: the program store keeps a derived view alive with its program.
        let records = unsafe { (*target.view).records() };
        let (field, method) = unsafe { (&*records, &*records.add(1)) };
        let (field_hit, method_hit) = match class {
            LeafReadClass::ForwardOwnOwn => (FieldHit::Own(field.c), FieldHit::Own(method.c)),
            LeafReadClass::ForwardOwnHolder => {
                (FieldHit::Own(field.c), FieldHit::Holder(method.c))
            }
            LeafReadClass::ForwardHolderOwn => {
                (FieldHit::Holder(field.c), FieldHit::Own(method.c))
            }
            LeafReadClass::ForwardHolderHolder => {
                (FieldHit::Holder(field.c), FieldHit::Holder(method.c))
            }
            _ => return None,
        };
        Some(Self {
            base: field.b,
            field: field_hit,
            method: method_hit,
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

/// The read a `CallEntry::reads` body answers with, by the state its records quickened to.
#[derive(Clone, Copy)]
pub(in crate::dispatch_fast) enum LeafRead {
    /// Its returning `GetField` (`returning_miss` of `kind`) on the object `base` names: the
    /// kind's hit (`returning_field_hit`), or for a holder a record prototype's method read
    /// with no call.
    Field {
        base: u16,
        kind: u8,
        cache_site: u16,
    },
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
