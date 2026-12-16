//! Leaf reads: the read arguments, field hits and leaf read plans of a memoized read.

use super::*;

/// Passed arguments stay in the call window; missing parameters read as absent.
#[derive(Clone, Copy)]
pub(super) struct ReadArguments {
    pub(super) registers: Registers,
    pub(super) base: Register,
    pub(super) passed: u16,
}

impl ReadArguments {
    /// A call that passes nothing, as `[[Get]]` calls a getter: `get` reads no register.
    pub(super) const NONE: Self = Self {
        registers: Registers(std::ptr::null_mut()),
        base: Register::from_raw(0),
        passed: 0,
    };

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn get(self, parameter: Register) -> Option<Value> {
        (parameter.raw() < self.passed).then(|| self.registers.get(self.base.offset(parameter.raw())))
    }

    /// The arguments a body of `params` parameters passes on in order.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
/// held by a record prototype (`own_bound_handlers`). Each hit is
/// its cache's own validated read, whatever the record's state when it runs.
#[derive(Clone, Copy)]
pub(super) enum FieldHit {
    Own(u16),
    Holder(u16),
}

impl FieldHit {
    /// Classifies `kind` as an own, holder, or other read row (`RowKind`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn classify(kind: RowKind) -> Option<FieldOrigin> {
        if own_bound_handlers().iter().any(|row| row.kind() == kind)
            || math_field_call_handlers()
                .iter()
                .any(|row| row.kind() == kind)
        {
            Some(FieldOrigin::Own)
        } else if kind == lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HELD_SITE_THIS, false).kind()
            || kind
                == lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HELD_SITE_REGISTER, false).kind()
        {
            Some(FieldOrigin::Holder)
        } else {
            None
        }
    }

    /// The hit on `object`; `None` for a miss.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn run(self, vm: &mut Vm, code: &ResidualProgram, object: Value) -> Option<Value> {
        match self {
            Self::Own(cache) => vm.primary_own_field_hit(code, object, cache),
            Self::Holder(cache) => vm.primary_record_holder_field_hit(code, object, cache),
        }
    }
}

/// The read form belongs to the view. A receiver miss alone cannot change it.
#[inline]
unsafe fn leaf_class(target: &ScriptCallTarget) -> LeafReadClass {
    // SAFETY: a read target holds its program's live view.
    let view = unsafe { &*target.view };
    view.records
        .leaf_class(|| classify_target_leaf(target.entry, view))
}

#[cold]
#[inline(never)]
fn classify_target_leaf(entry: CallEntry, view: &LaneView) -> LeafReadClass {
    let first = view.records.kind(0);
    match entry {
        CallEntry::Reads => classify_returning_record(first),
        CallEntry::ReadsElement => match FieldHit::classify(first) {
            Some(FieldOrigin::Own) => LeafReadClass::ElementOwn,
            Some(FieldOrigin::Holder) => LeafReadClass::ElementHolder,
            None => LeafReadClass::None,
        },
        CallEntry::ForwardsRead => classify_forward_records(first, view.records.kind(1)),
        _ => LeafReadClass::None,
    }
}

fn classify_forward_records(field: RowKind, method: RowKind) -> LeafReadClass {
    match (FieldHit::classify(field), FieldHit::classify(method)) {
        (Some(FieldOrigin::Own), Some(FieldOrigin::Own)) => LeafReadClass::ForwardOwnOwn,
        (Some(FieldOrigin::Own), Some(FieldOrigin::Holder)) => LeafReadClass::ForwardOwnHolder,
        (Some(FieldOrigin::Holder), Some(FieldOrigin::Own)) => LeafReadClass::ForwardHolderOwn,
        (Some(FieldOrigin::Holder), Some(FieldOrigin::Holder)) => {
            LeafReadClass::ForwardHolderHolder
        }
        _ => LeafReadClass::None,
    }
}

impl LeafRead {
    /// The read `target`'s records answer with, using its cached `LeafReadClass` or classifying once.
    ///
    /// # Safety
    /// `target` is a `CallEntry::reads` target of the running program, whose view holds its
    /// returning record first and, for an element read, its `GetIndex` record after it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) unsafe fn of(target: &ScriptCallTarget) -> Option<Self> {
        let class = unsafe { leaf_class(target) };
        // SAFETY: the program store keeps a derived view alive with its program.
        let records = unsafe { (*target.view).records() };
        let entry = unsafe { &*records };
        match class {
            LeafReadClass::FieldNested => Some(Self::Nested { site: entry.imm() }),
            LeafReadClass::FieldPrivate => Some(Self::Private {
                base: FieldBase(entry.b),
                atom: Atom::from_raw(entry.imm()),
                site: std::ptr::from_ref(entry).addr(),
                environment: target.env,
                function: target.function,
            }),
            LeafReadClass::ElementOwn | LeafReadClass::ElementHolder => {
                // SAFETY: an element read's index record immediately follows the field.
                let index = unsafe { (*records.add(1)).c };
                Some(Self::element(entry, class, index))
            }
            _ => returning_kind(class).map(|kind| Self::Field {
                base: FieldBase(entry.b),
                kind,
                cache_site: entry.c,
            }),
        }
    }

    #[inline]
    fn element(entry: &LaneInstruction, class: LeafReadClass, index: u16) -> Self {
        let field = if class == LeafReadClass::ElementOwn {
            FieldHit::Own(entry.c)
        } else {
            FieldHit::Holder(entry.c)
        };
        Self::Element {
            base: FieldBase(entry.b),
            field,
            index,
        }
    }

    /// The read's value for a call passing `arguments` on `this`; `None` for a miss.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn run(
        self,
        vm: &mut Vm,
        code: &ResidualProgram,
        arguments: ReadArguments,
        this: Value,
    ) -> Option<Value> {
        let base = |base: FieldBase| read_base_in_lane(base, arguments, this);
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

/// The returning field read row kinds (`CallEntry::Reads`) and the leaf class each answers as,
/// read both ways (`returning_kind`, `classify_returning_record`).
macro_rules! returning_field_classes {
    ($($class:ident => $variant:ident,)*) => {
        const RETURNING_FIELD_CLASSES: [(LeafReadClass, u8); 6] =
            [$((LeafReadClass::$class, $variant),)*];

        /// The leaf class of a returning field read row `kind`, by its row's kind.
        fn returning_class_of(kind: RowKind) -> LeafReadClass {
            $(
                if kind == returning_row_of!(quench_runtime::bytecode::FIELD_READ, $variant, NOT_LEAF).kind() {
                    return LeafReadClass::$class;
                }
            )*
            LeafReadClass::None
        }
    };
}

returning_field_classes! {
    FieldNested => RETURNING_FIELD_NESTED,
    FieldPrivate => RETURNING_FIELD_PRIVATE,
    FieldPolymorphic => RETURNING_FIELD_POLYMORPHIC,
    FieldOwn => RETURNING_FIELD_OWN,
    FieldHolder => RETURNING_FIELD_HOLDER,
    FieldInherited => RETURNING_FIELD_INHERITED,
}

/// The returning row kind of a field read class, if it returns from the frame.
#[inline]
fn returning_kind(class: LeafReadClass) -> Option<u8> {
    RETURNING_FIELD_CLASSES
        .iter()
        .find(|(known, _)| *known == class)
        .map(|&(_, kind)| kind)
}

/// Classifies a returning field read row kind (`CallEntry::Reads`) into its `LeafReadClass`.
fn classify_returning_record(kind: RowKind) -> LeafReadClass {
    if returning_own_row(kind) {
        return LeafReadClass::FieldOwn;
    }
    returning_class_of(kind)
}

/// The dense element a parameter `index` names, of the array `field` reads from `object`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn element_read(
    vm: &mut Vm,
    code: &ResidualProgram,
    field: FieldHit,
    object: Value,
    index: u16,
    arguments: ReadArguments,
) -> Option<Value> {
    let array = field.run(vm, code, object)?;
    vm.direct_dense_element(array, arguments.get(Register::from_raw(index))?)
}

/// The nested own read of field site `site` of the running program.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
    pub(super) base: FieldBase,
    pub(super) field: FieldHit,
    pub(super) method: FieldHit,
}

impl ForwardRead {
    /// The reads `target`'s records answer with, dispatching on its cached `LeafReadClass`.
    ///
    /// # Safety
    /// `target` is a `CallEntry::ForwardsRead` target of the running program, whose view
    /// holds its method read after its field read.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) unsafe fn of(target: &ScriptCallTarget) -> Option<Self> {
        let class = unsafe { leaf_class(target) };
        // SAFETY: the program store keeps a derived view alive with its program.
        let records = unsafe { (*target.view).records() };
        let (field, method) = unsafe { (&*records, &*records.add(1)) };
        let (field_hit, method_hit) = match class {
            LeafReadClass::ForwardOwnOwn => (FieldHit::Own(field.c), FieldHit::Own(method.c)),
            LeafReadClass::ForwardOwnHolder => (FieldHit::Own(field.c), FieldHit::Holder(method.c)),
            LeafReadClass::ForwardHolderOwn => (FieldHit::Holder(field.c), FieldHit::Own(method.c)),
            LeafReadClass::ForwardHolderHolder => {
                (FieldHit::Holder(field.c), FieldHit::Holder(method.c))
            }
            _ => return None,
        };
        Some(Self {
            base: FieldBase(field.b),
            field: field_hit,
            method: method_hit,
        })
    }

    /// The method the body calls and its receiver, for a call passing `arguments` on `this`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn method(
        self,
        vm: &mut Vm,
        code: &ResidualProgram,
        arguments: ReadArguments,
        this: Value,
    ) -> Option<(Value, Value)> {
        let base = read_base_in_lane(self.base, arguments, this)?;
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
        base: FieldBase,
        kind: u8,
        cache_site: u16,
    },
    /// Its nested own read (`nested_own_field_hit`) of field site `site`.
    Nested { site: u32 },
    /// Its field record's hit, then the dense element the parameter `index` names.
    Element {
        base: FieldBase,
        field: FieldHit,
        index: u16,
    },
    /// Its returning private field read (`RETURNING_FIELD_PRIVATE`) of `atom` at its record
    /// `site`, under the home the callee's environment `environment` finds.
    Private {
        base: FieldBase,
        atom: quench_runtime::bytecode::Atom,
        site: usize,
        environment: Value,
        function: u32,
    },
}
