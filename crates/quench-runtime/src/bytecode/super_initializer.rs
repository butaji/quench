//! A derived constructor whose body constructs its parent, then only initializes `this`
//! (`Function::super_initializer`).
use super::{
    AtomTable, Constant, ConstructArguments, Function, ImmediateLayout, InitializerConstant,
    InitializerStore, InitializerValue, Register, RegisterWindow, SUPER_BASE_BINDING, Traits,
    WideInstruction,
};
use smallvec::SmallVec;

/// `constructor(a, b) { super(a, 0); this.f = b; this.g = null; }`: what the parent's
/// parameters take, in order, then the stores the body makes to the receiver the parent
/// returned. Every value is a parameter as passed or a primitive constant, so the body runs
/// no guest code of its own.
pub struct SuperInitializer {
    pub arguments: SmallVec<[InitializerValue; 4]>,
    pub stores: SmallVec<[InitializerStore; 4]>,
    /// Whether the body passes every argument it was given on to the parent
    /// (`constructor(...args) { super(...args); this.f = 1; }`), whose `arguments` are then none.
    pub forwards: bool,
}

/// Whether `call` reads the active function's parent: the `SUPER_BASE_BINDING` intrinsic
/// `base` called with the `undefined` receiver `receiver` and the function `active` loaded,
/// alone in the call's window at `window`.
pub(super) fn calls_super_base(
    atoms: &AtomTable,
    constants: &[Constant],
    [active, base, receiver, call]: [&WideInstruction; 4],
    window: Option<Register>,
) -> bool {
    active.op().traits().has(Traits::CAPTURE_LOAD)
        && base.op().traits().has(Traits::NAME_LEAF)
        && usize::try_from(base.atom_index())
            .ok()
            .and_then(|atom| atoms.get(atom))
            == Some(SUPER_BASE_BINDING)
        && receiver.op().traits().has(Traits::CONSTANT_LOAD)
        && matches!(
            constants.get(receiver.constant_index()),
            Some(Constant::Undefined)
        )
        && call.op().traits().has(Traits::PLAIN_CALL)
        && call.b() == base.result_register()
        && call.c() == receiver.result_register()
        && ImmediateLayout::argument_count(call.imm()) == 1
        && Some(ImmediateLayout::call_window_base(call.imm())) == window
}

/// The temporaries such a body wrote, latest last: a parameter's load or a primitive
/// constant's.
struct Temporaries<'a> {
    params: u16,
    constants: &'a [Constant],
    written: SmallVec<[(Register, InitializerValue); 8]>,
}

impl Temporaries<'_> {
    fn value(&self, register: Register) -> Option<InitializerValue> {
        self.written
            .iter()
            .rev()
            .find(|(written, _)| *written == register)
            .map(|(_, value)| *value)
    }

    /// The values of a construction's argument window, in order.
    fn window_values(&self, window: RegisterWindow) -> Option<SmallVec<[InitializerValue; 4]>> {
        (0..window.count)
            .map(|index| self.value(window.base + index))
            .collect()
    }

    /// Records `instruction` when it writes a temporary these model, which writes nothing else.
    fn write(&mut self, instruction: &WideInstruction) -> bool {
        if instruction.result_flags() != 0 {
            return false;
        }
        let op = instruction.op();
        let value = if op.traits().has(Traits::PLAIN_LOCAL_LOAD) {
            u16::try_from(instruction.local_slot())
                .ok()
                .filter(|parameter| *parameter < self.params)
                .map(|parameter| InitializerValue::Parameter {
                    parameter,
                    fallback: None,
                })
        } else if op.traits().has(Traits::CONSTANT_LOAD) {
            InitializerConstant::of(self.constants, instruction.constant_index())
                .map(InitializerValue::Constant)
        } else {
            None
        };
        value
            .map(|value| self.written.push((instruction.result_register(), value)))
            .is_some()
    }

    /// Records the temporaries `records` writes next, and returns the record after them.
    fn written_until(
        &mut self,
        records: &mut impl Iterator<Item = WideInstruction>,
    ) -> Option<WideInstruction> {
        records.find(|record| !self.write(record))
    }
}

/// The register a body's first records leave the active function's parent in
/// (`calls_super_base`), whose window the rewrite may have filled with a copy.
fn super_base(
    records: &mut impl Iterator<Item = WideInstruction>,
    atoms: &AtomTable,
    constants: &[Constant],
) -> Option<Register> {
    let (active, base, receiver, mut call) = (
        records.next()?,
        records.next()?,
        records.next()?,
        records.next()?,
    );
    // A body that does not start with this shape is not a super initializer; reading a
    // result register before proving the opcode would ask a field the layout does not have.
    if !active.op().traits().has(Traits::CAPTURE_LOAD)
        || !base.op().traits().has(Traits::NAME_LEAF)
        || !receiver.op().traits().has(Traits::CONSTANT_LOAD)
    {
        return None;
    }
    let mut window = active.result_register();
    if call.op().traits().has(Traits::REGISTER_COPY)
        && call.result_flags() == 0
        && call.register_b() == window
    {
        window = call.result_register();
        call = records.next()?;
    }
    calls_super_base(
        atoms,
        constants,
        [&active, &base, &receiver, &call],
        Some(window),
    )
    .then(|| call.result_register())
}

impl Function {
    /// Whether the body is the return of `undefined` alone, as a class without a constructor
    /// or with an empty one has it.
    pub fn only_returns_undefined(&self, constants: &[Constant]) -> bool {
        let mut records = self.instructions();
        let mut temporaries = Temporaries {
            params: self.params,
            constants,
            written: SmallVec::new(),
        };
        self.handlers.is_empty()
            && temporaries
                .written_until(&mut records)
                .is_some_and(|record| returns_undefined(&temporaries, &record))
            && records.next().is_none()
    }

    /// Whether this is a derived constructor of simple parameters whose activation binds
    /// nothing a `SuperInitializer` leaves out: no handler, `arguments`, rest list, or fields
    /// and private elements of its own.
    fn constructs_parent_plainly(&self) -> bool {
        self.derived_constructor
            && self.handlers.is_empty()
            && self.arguments_slot.is_none()
            && self.instance_initializer().is_none()
            && !self.rest
            && self.simple_parameters
    }

    /// Whether this is a derived constructor of one rest parameter whose activation binds
    /// nothing a forwarding `SuperInitializer` leaves out: no handler, `arguments`, or fields
    /// and private elements of its own.
    fn constructs_parent_with_rest(&self) -> bool {
        self.derived_constructor
            && self.rest
            && self.params == 1
            && self.handlers.is_empty()
            && self.arguments_slot.is_none()
            && self.instance_initializer().is_none()
    }

    /// The body as a `SuperInitializer`, for a derived constructor of simple parameters with
    /// no fields or private elements of its own (`instance_initializer`): the parent read
    /// (`super_base`), the `super(...)` construction of parameters and primitive constants,
    /// the receiver's binding, stores of such values to `this`, and the return of `undefined`.
    pub fn super_initializer(
        &self,
        atoms: &AtomTable,
        constants: &[Constant],
    ) -> Option<SuperInitializer> {
        if self.constructs_parent_with_rest() {
            return self.rest_super_initializer(atoms, constants);
        }
        if !self.constructs_parent_plainly() {
            return None;
        }
        let mut records = self.instructions();
        let parent = super_base(&mut records, atoms, constants)?;
        let mut temporaries = Temporaries {
            params: self.params,
            constants,
            written: SmallVec::new(),
        };
        let construct = temporaries
            .written_until(&mut records)
            .filter(|record| record.op().traits().has(Traits::CONSTRUCTION))?;
        let ConstructArguments::Registers(window) = construct.construct_arguments() else {
            return None;
        };
        let (check, binds) = (records.next()?, records.next()?);
        if !binds_parent_construct(parent, [&construct, &check, &binds]) {
            return None;
        }
        Some(SuperInitializer {
            arguments: temporaries.window_values(window)?,
            stores: this_stores(&mut temporaries, &mut records)?,
            forwards: false,
        })
    }

    /// The body of `constructor(...args) { super(...args); this.f = 1; }` as a
    /// `SuperInitializer` that forwards every argument: the parent read (`super_base`), the
    /// argument array made from the rest list (`rest_spread`), the construction spreading it,
    /// the receiver's binding, and stores of primitive constants to `this`. A store of the
    /// list itself, which a parameter names, is no constant, so it declines.
    fn rest_super_initializer(
        &self,
        atoms: &AtomTable,
        constants: &[Constant],
    ) -> Option<SuperInitializer> {
        let mut records = self.instructions();
        let parent = super_base(&mut records, atoms, constants)?;
        let array = rest_spread(&mut records)?;
        let (construct, check, binds) = (records.next()?, records.next()?, records.next()?);
        let mut temporaries = Temporaries {
            params: 0,
            constants,
            written: SmallVec::new(),
        };
        let stores: SmallVec<[InitializerStore; 4]> = this_stores(&mut temporaries, &mut records)
            .filter(|_| {
                // The arguments are decoded once the record is proved the parent's construction.
                binds_parent_construct(parent, [&construct, &check, &binds])
                    && matches!(construct.construct_arguments(), ConstructArguments::Array(spread) if spread == array)
            })?;
        stores
            .iter()
            .all(|store| matches!(store.value, InitializerValue::Constant(_)))
            .then(|| SuperInitializer {
                arguments: SmallVec::new(),
                stores,
                forwards: true,
            })
    }
}

/// Whether `construct`, `check` and `binds` are the `super(...)` construction of the parent in
/// register `parent`, the check it makes, and the binding of its result as the receiver.
fn binds_parent_construct(
    parent: Register,
    [construct, check, binds]: [&WideInstruction; 3],
) -> bool {
    construct.op().traits().has(Traits::CONSTRUCTION)
        && construct.is_super_construct()
        && construct.result_flags() == 0
        && construct.b() == parent
        && check.op().traits().has(Traits::SUPER_CALL_CHECK)
        && binds.op().traits().has(Traits::BINDS_THIS)
        && binds.a() == construct.result_register()
}

/// The register of the array `super(...args)` builds from the rest list: its creation, the load
/// of the list (the first parameter) and the spread of the list into it.
fn rest_spread(records: &mut impl Iterator<Item = WideInstruction>) -> Option<Register> {
    let (array, list, append) = (records.next()?, records.next()?, records.next()?);
    (array.op().traits().has(Traits::ARRAY_MAKE)
        && list.op().traits().has(Traits::PLAIN_LOCAL_LOAD)
        && list.local_slot() == 0
        && append.op().traits().has(Traits::ARRAY_APPEND)
        && append.register_a() == array.result_register()
        && append.optional_register_b() == Some(list.result_register())
        && append.boolean_field(super::InstructionField::C) == Some(true))
    .then(|| array.result_register())
}

/// Whether `record` returns a temporary holding `undefined`.
fn returns_undefined(temporaries: &Temporaries<'_>, record: &WideInstruction) -> bool {
    record.op().traits().has(Traits::RETURN_VALUE)
        && temporaries.value(record.register_a())
            == Some(InitializerValue::Constant(InitializerConstant::Undefined))
}

/// The stores to `this` of the temporaries `records` writes, up to the return of `undefined`
/// that ends them.
fn this_stores(
    temporaries: &mut Temporaries<'_>,
    records: &mut impl Iterator<Item = WideInstruction>,
) -> Option<SmallVec<[InitializerStore; 4]>> {
    let mut stores = SmallVec::new();
    loop {
        let record = temporaries.written_until(records)?;
        if !record.stores_to_this() {
            return (returns_undefined(temporaries, &record) && records.next().is_none())
                .then_some(stores);
        }
        stores.push(InitializerStore {
            atom: record.imm(),
            site: record.c(),
            value: temporaries.value(record.register_a())?,
            home: None,
        });
    }
}
