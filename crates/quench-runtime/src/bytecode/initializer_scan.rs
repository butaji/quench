//! The initializer-store scan: records a `this.f = ...` body reads, and its scan state.

#[allow(unused_imports)]
use super::*;

/// One initializer scan's state: each defaulted parameter's fallback number, the stores found
/// so far and the temporaries they read.
pub(super) struct InitializerScan {
    pub(super) fallbacks: SmallVec<[Option<f64>; 4]>,
    pub(super) stores: Vec<InitializerStore>,
    pub(super) temporaries: initializer_stores::Temporaries,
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
    pub(super) fn window<const N: usize>(self) -> Option<&'a [WideInstruction; N]> {
        self.instructions.get(self.pc..)?.first_chunk::<N>()
    }

    /// The record index `offset` past `pc`, as a jump target.
    pub(super) fn target(self, offset: usize) -> u32 {
        (self.pc + offset) as u32
    }

    /// The register `register` names when it is a parameter.
    pub(super) fn parameter(self, register: Register) -> Option<Register> {
        (register < self.params).then_some(register)
    }

    /// The number a primitive `LoadConst` loads.
    pub(super) fn number(self, load: &WideInstruction) -> Option<f64> {
        match self.constants.get(load.constant_index()) {
            Some(Constant::Number(number)) if load.op() == Op::LoadConst => Some(*number),
            _ => None,
        }
    }
}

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
    pub(super) fn step(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        self.defaulted_parameter(cursor)
            .or_else(|| self.conditional_store(cursor))
            .or_else(|| self.initializer_store(cursor))
            .or_else(|| self.temporary_writes(cursor))
    }

    /// Whether every defaulted parameter is read by one of the stores: a store the model
    /// leaves out, when none reads its fallback, is not an initializer.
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
    pub(super) fn stores_parameter(&self, p: Register) -> bool {
        self.stores
            .iter()
            .any(|stored: &InitializerStore| stored.parameter() == Some(p))
    }

    /// `if (!p) p = k`, before any store of `p`.
    pub(super) fn defaulted_parameter(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let [jump, load] = cursor.window::<DEFAULTED_PARAMETER_RECORDS>()?;
        // Field A is a register only once the record is known to be the jump.
        if jump.op() != Op::JumpTrue {
            return None;
        }
        let p = cursor.parameter(jump.register_a())?;
        let k = cursor.number(load)?;
        let unset = self.fallbacks[usize::from(p)].is_none() && !self.stores_parameter(p);
        (jump.jump_target() == cursor.target(DEFAULTED_PARAMETER_RECORDS)
            && load.result_register() == p
            && unset)
            .then(|| {
                self.fallbacks[usize::from(p)] = Some(k);
                DEFAULTED_PARAMETER_RECORDS
            })
    }

    /// `this.f = (p ? p : k)`: a `JumpFalse` of the parameter over its copy into a temporary,
    /// else the constant's load into it, then the temporary's store.
    pub(super) fn conditional_store(&mut self, cursor: ScanCursor<'_>) -> Option<usize> {
        let [jump, copy, skip, load, set] = cursor.window::<CONDITIONAL_STORE_RECORDS>()?;
        if jump.op() != Op::JumpFalse {
            return None;
        }
        let p = cursor.parameter(jump.register_a())?;
        let k = cursor.number(load)?;
        let copied = copy.result_register();
        let shaped = conditional_jump_shaped(cursor, jump, copy, skip, p)
            && load.result_register() == copied
            && set.stores_to_this()
            && set.register_a() == copied;
        if !shaped || self.fallbacks[usize::from(p)].is_some() {
            return None;
        }
        self.stores.push(InitializerStore {
            atom: set.imm(),
            site: set.c(),
            value: InitializerValue::Parameter {
                parameter: p,
                fallback: Some(k),
            },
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
                parameter: p,
                fallback: self.fallbacks[usize::from(p)],
            },
            None => self.temporaries.value(set.register_a())?,
        };
        self.stores.push(InitializerStore {
            atom: set.imm(),
            site: set.c(),
            value,
        });
        Some(1)
    }

    /// The temporary writes `Temporaries::consume` takes at `cursor`.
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
        && copy.op() == Op::Move
        && copy.register_b() == p
        && copy.result_register() >= cursor.params
        && skip.op() == Op::Jump
        && skip.jump_target() == cursor.target(CONDITIONAL_STORE_OFFSET)
}

/// Whether `load` loads the `undefined` constant.
pub(super) fn loads_undefined_constant(load: &WideInstruction, constants: &[Constant]) -> bool {
    load.op() == Op::LoadConst
        && matches!(
            constants.get(load.constant_index()),
            Some(Constant::Undefined)
        )
}
