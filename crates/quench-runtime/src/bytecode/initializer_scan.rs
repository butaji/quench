//! The initializer-store scan: records a `this.f = ...` body reads, and its scan state.

use super::*;

/// One initializer scan's state: each defaulted parameter's fallback number, the stores found
/// so far and the temporaries they read.
pub(super) struct InitializerScan {
    pub(super) fallbacks: SmallVec<[Option<f64>; 4]>,
    pub(super) stores: Vec<InitializerStore>,
    pub(super) temporaries: initializer_stores::Temporaries,
    /// The register a base class constructor loaded its receiver into, which its field defines
    /// name (`receiver_load`).
    pub(super) receiver: Option<Register>,
    /// The register its class's private-name home was loaded into, with the `LoadCapture`
    /// immediate that loaded it (`home_load`), which its private field defines name.
    pub(super) home: Option<(Register, u32)>,
}

/// The records an initializer scan reads from `pc` on, with what they are read against.
#[derive(Clone, Copy)]
pub(super) struct ScanCursor<'a> {
    pub(super) instructions: &'a [WideInstruction],
    pub(super) pc: usize,
    pub(super) constants: &'a [Constant],
    pub(super) params: u16,
}

impl<'a> ScanCursor<'a> {
    /// The `N` records from `pc` on, when that many remain.
    #[inline]
    pub(super) fn window<const N: usize>(self) -> Option<&'a [WideInstruction; N]> {
        self.instructions.get(self.pc..)?.first_chunk::<N>()
    }

    /// The record index `offset` past `pc`, as a jump target.
    #[inline]
    pub(super) fn target(self, offset: usize) -> u32 {
        (self.pc + offset) as u32
    }

    /// The register `register` names when it is a parameter.
    #[inline]
    pub(super) fn parameter(self, register: Register) -> Option<Register> {
        (register.raw() < self.params).then_some(register)
    }

    /// Only a plain load of the requested kind can introduce a receiver or home temporary.
    fn temporary_load(self, load: &WideInstruction, kind: Traits) -> Option<Register> {
        if !load.op().traits().has(kind) || load.result_flags() != 0 {
            return None;
        }
        let register = load.result_register();
        (register.raw() >= self.params).then_some(register)
    }

    /// A receiver temporary, its private brand check and the matching field write.
    fn private_assignment(self) -> Option<(Register, &'a WideInstruction)> {
        let [load, check, set] = self.window::<PRIVATE_STORE_RECORDS>()?;
        let register = self.temporary_load(load, Traits::THIS_LEAF)?;
        if !check.op().checks_private_brand()
            || check.register_in(InstructionField::A) != Some(register)
            || !set
                .op()
                .field_store()
                .is_some_and(|store| store.receiver == StoreReceiver::Register)
            || set.register_b() != register
            || set.atom_index() != check.atom_index()
            || set.register_a() == register
        {
            return None;
        }
        Some((register, set))
    }

    /// The number a primitive `LoadConst` loads.
    #[inline]
    pub(super) fn number(self, load: &WideInstruction) -> Option<f64> {
        let index = load.immediate_as(ImmediateRole::ConstantIndex)?;
        match self.constants.get(index as usize) {
            Some(Constant::Number(number)) if load.op().traits().has(Traits::CONSTANT_LOAD) => {
                Some(*number)
            }
            _ => None,
        }
    }
}

/// Receiver load, brand check, store.
const PRIVATE_STORE_RECORDS: usize = 3;

/// Records of a base class constructor's skip over the constant fields its receiver may hold
/// (`compile::class::emit_instance_fields`): the `ConstantFieldsHeld` test and its jump.
pub(super) const HELD_FIELDS_SKIP_RECORDS: usize = 2;

/// Records of the defaulted parameter pattern `if (!p) p = k`: its jump and its constant load.
pub(super) const DEFAULTED_PARAMETER_RECORDS: usize = 2;
/// Records of `this.f = (p ? p : k)`: its jump, copy, skip, load and store.
pub(super) const CONDITIONAL_STORE_RECORDS: usize = 5;
/// The record offset the jump of `this.f = (p ? p : k)` lands on: its constant load.
pub(super) const CONDITIONAL_LOAD_OFFSET: usize = 3;
/// The record offset its skip lands on: its store.
pub(super) const CONDITIONAL_STORE_OFFSET: usize = 4;

impl InitializerScan {
    /// One initializer step at `cursor`: the records it consumed, or `None` where none matches.
    #[inline]
    pub(super) fn step(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        self.defaulted_parameter(cursor)
            .or_else(|| self.conditional_store(cursor))
            .or_else(|| self.initializer_store(cursor))
            .or_else(|| self.field_define(cursor))
            .or_else(|| self.private_field_define(cursor))
            .or_else(|| self.private_field_store(cursor))
            .or_else(|| self.held_fields_skip(cursor))
            .or_else(|| self.receiver_load(cursor))
            .or_else(|| self.temporary_writes(cursor))
            .or_else(|| self.home_load(cursor))
    }

    /// Adds `store` to the stores in order, or, where an earlier store gave its field, gives that
    /// field the later value in place: a field a define or store made is an own writable data
    /// property of the fresh receiver, which a later store of it overwrites without moving it.
    fn record(&mut self, store: InitializerStore) {
        match self
            .stores
            .iter_mut()
            .find(|stored| stored.atom == store.atom && stored.home == store.home)
        {
            Some(stored) => stored.value = store.value,
            None => self.stores.push(store),
        }
    }

    /// The receiver's register while it still holds the receiver: no temporary wrote it since.
    fn receiver_register(&self) -> Option<Register> {
        self.receiver
            .filter(|register| self.temporaries.value(*register).is_none())
    }

    /// The private-name home's register while it still holds the home: nothing wrote it since.
    fn home_register(&self) -> Option<(Register, u32)> {
        self.home
            .filter(|(register, _)| self.temporaries.value(*register).is_none())
    }

    /// A base class constructor's load of its private names' home from its closure, after its
    /// receiver's, which its private field defines name (`private_field_define`). A capture load
    /// a nested construction reads through takes that step first (`temporary_writes`); the home's
    /// register holds no temporary's value, so any other read of it ends the scan.
    pub(super) fn home_load(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let [load] = cursor.window::<1>()?;
        let register = cursor.temporary_load(load, Traits::CAPTURE_LOAD)?;
        let loads = self.home.is_none()
            && self
                .receiver_register()
                .is_some_and(|receiver| receiver != register);
        loads.then(|| {
            self.temporaries.forget(register);
            self.home = Some((register, load.imm()));
            1
        })
    }

    /// A private field define on the receiver, under the home `home_load` read, of the value a
    /// temporary holds.
    pub(super) fn private_field_define(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let [define] = cursor.window::<1>()?;
        if !define.op().traits().has(Traits::PRIVATE_FIELD_DEFINE)
            || Some(define.register_b()) != self.receiver_register()
        {
            return None;
        }
        let (home, capture) = self.home_register()?;
        if define.register_in(InstructionField::C) != Some(home)
            || self
                .stores
                .iter()
                .any(|stored| stored.atom == Atom::from_raw(define.imm()) && stored.home.is_some())
        {
            return None;
        }
        let value = self.temporaries.value(define.register_a())?;
        self.record(InitializerStore {
            atom: Atom::from_raw(define.imm()),
            site: 0,
            value,
            home: Some(capture),
        });
        Some(1)
    }

    /// `this.#f = v` of a private field the body defined: the receiver's load, the brand check
    /// it passes (the receiver holds the field) and the store, of a parameter or a temporary.
    pub(super) fn private_field_store(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let (register, set) = cursor.private_assignment()?;
        let atom = Atom::from_raw(set.imm());
        let home = self
            .stores
            .iter()
            .find(|stored| stored.atom == atom && stored.home.is_some())?
            .home;
        let value = match cursor.parameter(set.register_a()) {
            Some(p) => InitializerValue::Parameter {
                parameter: p.raw(),
                fallback: self.fallbacks[p.index()],
            },
            None => self.temporaries.value(set.register_a())?,
        };
        // The load wrote the receiver into its register, which then holds no temporary's
        // value, nor the home.
        self.temporaries.forget(register);
        if self.home.is_some_and(|(home, _)| home == register) {
            self.home = None;
        }
        self.record(InitializerStore {
            atom,
            site: 0,
            value,
            home,
        });
        Some(PRIVATE_STORE_RECORDS)
    }

    /// A base class constructor's load of its receiver, before any store, which its field
    /// defines then name (`field_define`).
    pub(super) fn receiver_load(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let [load] = cursor.window::<1>()?;
        let register = cursor.temporary_load(load, Traits::THIS_LEAF)?;
        (self.receiver.is_none() && self.stores.is_empty()).then(|| {
            self.receiver = Some(register);
            1
        })
    }

    /// The skip over the leading constant fields a preshaped receiver holds
    /// (`Op::ConstantFieldsHeld`): taken or not, the receiver ends holding the fields its defines
    /// give, so the scan reads those defines. It covers only constant loads and field defines.
    pub(super) fn held_fields_skip(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let [test, jump] = cursor.window::<HELD_FIELDS_SKIP_RECORDS>()?;
        let receiver = self.receiver_register()?;
        let end = jump.immediate_as(ImmediateRole::JumpTarget)?;
        if !test.op().tests_held_fields()
            || test.register_in(InstructionField::B) != Some(receiver)
            || !jump.op().traits().has(Traits::JUMPS_ON_TRUE)
            || jump.register_in(InstructionField::A) != test.defined_register()
        {
            return None;
        }
        cursor
            .instructions
            .get(cursor.pc + HELD_FIELDS_SKIP_RECORDS..end as usize)?
            .iter()
            .all(|record| {
                record.op().traits().has(Traits::CONSTANT_LOAD)
                    || (record.op().traits().has(Traits::FIELD_DEFINE)
                        && record.register_b() == receiver)
            })
            .then_some(HELD_FIELDS_SKIP_RECORDS)
    }

    /// A field define on the receiver of the value a temporary holds.
    pub(super) fn field_define(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let [define] = cursor.window::<1>()?;
        if !define.op().traits().has(Traits::FIELD_DEFINE)
            || Some(define.register_b()) != self.receiver_register()
        {
            return None;
        }
        let value = self.temporaries.value(define.register_a())?;
        self.record(InitializerStore {
            atom: Atom::from_raw(define.imm()),
            site: define.c(),
            value,
            home: None,
        });
        Some(1)
    }

    /// Whether every defaulted parameter is read by one of the stores: a store the model
    /// leaves out, when none reads its fallback, is not an initializer.
    #[inline]
    pub(super) fn defaults_are_read(&self) -> bool {
        self.fallbacks.iter().enumerate().all(|(p, fallback)| {
            fallback.is_none()
                || self
                    .stores
                    .iter()
                    .any(|stored: &InitializerStore| stored.parameter().map(usize::from) == Some(p))
        })
    }

    /// Whether an initializer store already writes parameter `p`.
    #[inline]
    pub(super) fn stores_parameter(&self, p: Register) -> bool {
        self.stores
            .iter()
            .any(|stored: &InitializerStore| stored.parameter() == Some(p.raw()))
    }

    /// `if (!p) p = k`, before any store of `p`.
    pub(super) fn defaulted_parameter(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let [jump, load] = cursor.window::<DEFAULTED_PARAMETER_RECORDS>()?;
        // Field A is a register only once the record is known to be the jump.
        if !jump.op().traits().has(Traits::JUMPS_ON_TRUE) {
            return None;
        }
        let p = cursor.parameter(jump.register_a())?;
        let k = cursor.number(load)?;
        let unset = self.fallbacks[p.index()].is_none() && !self.stores_parameter(p);
        (jump.jump_target() == cursor.target(DEFAULTED_PARAMETER_RECORDS)
            && load.result_register() == p
            && unset)
            .then(|| {
                self.fallbacks[p.index()] = Some(k);
                DEFAULTED_PARAMETER_RECORDS
            })
    }

    /// `this.f = (p ? p : k)`: a `JumpFalse` of the parameter over its copy into a temporary,
    /// else the constant's load into it, then the temporary's store.
    pub(super) fn conditional_store(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let [jump, copy, skip, load, set] = cursor.window::<CONDITIONAL_STORE_RECORDS>()?;
        if !jump.op().traits().has(Traits::JUMPS_ON_FALSE) {
            return None;
        }
        let p = cursor.parameter(jump.register_a())?;
        let k = cursor.number(load)?;
        let copied = copy.defined_register();
        let shaped = conditional_jump_shaped(cursor, jump, copy, skip, p)
            && load.defined_register() == copied
            && set.stores_to_this()
            && Some(set.register_a()) == copied;
        if !shaped || self.fallbacks[p.index()].is_some() {
            return None;
        }
        self.record(InitializerStore {
            atom: Atom::from_raw(set.imm()),
            site: set.c(),
            value: InitializerValue::Parameter {
                parameter: p.raw(),
                fallback: Some(k),
            },
            home: None,
        });
        Some(CONDITIONAL_STORE_RECORDS)
    }

    /// A store of a parameter, which carries its fallback number, or of a temporary.
    pub(super) fn initializer_store(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let [set] = cursor.window::<1>()?;
        if !set.stores_to_this() {
            return None;
        }
        let value = match cursor.parameter(set.register_a()) {
            Some(p) => InitializerValue::Parameter {
                parameter: p.raw(),
                fallback: self.fallbacks[p.index()],
            },
            None => self.temporaries.value(set.register_a())?,
        };
        self.record(InitializerStore {
            atom: Atom::from_raw(set.imm()),
            site: set.c(),
            value,
            home: None,
        });
        Some(1)
    }

    /// The temporary writes `Temporaries::consume` takes at `cursor`.
    #[inline]
    pub(super) fn temporary_writes(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        self.temporaries.consume(
            cursor.instructions,
            cursor.pc,
            (cursor.params, &self.fallbacks, cursor.constants),
            &mut self.stores,
        )
    }
}

/// The jump, copy and skip of `this.f = (p ? p : k)` for parameter `p`: the jump falls over the
/// copy to the load, the copy moves `p` into a temporary, and the skip lands on the store.
pub(super) fn conditional_jump_shaped(
    cursor: ScanCursor<'_>,
    jump: &WideInstruction,
    copy: &WideInstruction,
    skip: &WideInstruction,
    p: Register,
) -> bool {
    jump.jump_target() == cursor.target(CONDITIONAL_LOAD_OFFSET)
        && copy.op().copies_register()
        && copy.register_b() == p
        && copy.result_register() >= Register::from_raw(cursor.params)
        && skip.op().traits().has(Traits::UNCONDITIONAL_JUMP)
        && skip.jump_target() == cursor.target(CONDITIONAL_STORE_OFFSET)
}

/// Whether `load` loads the `undefined` constant.
#[inline]
pub(super) fn loads_undefined_constant(load: &WideInstruction, constants: &[Constant]) -> bool {
    load.op().traits().has(Traits::CONSTANT_LOAD)
        && matches!(
            constants.get(load.constant_index()),
            Some(Constant::Undefined)
        )
}
