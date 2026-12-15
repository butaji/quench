//! The constant table every frontend and the Wasm lowering interns into: a constant is held
//! once however many instructions load it, as V8's `ConstantArrayBuilder` keeps one entry per
//! Smi and number (dotnet-aot-wasm: 16 MB of constants, nearly all repeats). A constant's
//! identity is its exact bits, so `-0` and each NaN payload keep their own entries.
use super::Constant;

/// A constant's identity for deduplication, borrowed from it: numbers by their bits, so
/// `-0` and each NaN payload stay distinct.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ConstantKey<'a> {
    Number(u64),
    ExactInt64(i64),
    Float64(u64),
    WasmBits64(u64),
    WasmV128(&'a [u8; crate::wasm::V128_BYTES]),
    String(&'a str),
    StringUnits(&'a [u16]),
    BigInt(&'a num_bigint::BigInt),
    Boolean(bool),
    /// `null` (true) or `undefined` (false).
    Nullish(bool),
}

impl<'a> From<&'a Constant> for ConstantKey<'a> {
    fn from(value: &'a Constant) -> Self {
        match value {
            Constant::Number(value) => Self::Number(value.to_bits()),
            Constant::ExactInt64(value) => Self::ExactInt64(*value),
            Constant::Float64(value) => Self::Float64(value.to_bits()),
            Constant::WasmBits64(bits) => Self::WasmBits64(*bits),
            Constant::WasmV128(bits) => Self::WasmV128(bits),
            Constant::String(value) => Self::String(value),
            Constant::StringUnits(value) => Self::StringUnits(value),
            Constant::BigInt(value) => Self::BigInt(value),
            Constant::Boolean(value) => Self::Boolean(*value),
            Constant::Null | Constant::Undefined => Self::Nullish(matches!(value, Constant::Null)),
        }
    }
}

/// The hash of a constant's identity, shared by every table keyed by it.
pub(crate) fn constant_key_hash(key: ConstantKey<'_>) -> u64 {
    use std::hash::BuildHasher as _;
    rustc_hash::FxBuildHasher.hash_one(key)
}

/// A constant table: each constant is held once. The index holds constant indices only (4
/// bytes an entry), hashed and compared by the constants they name.
#[derive(Default)]
pub(crate) struct ConstantPool {
    constants: Vec<Constant>,
    index: hashbrown::HashTable<u32>,
    /// Constants the pool handed to its program (`settle`), indexed before `constants`.
    settled: usize,
}

/// The constant at `position`, `settled` being the table `settle` handed out before `constants`.
fn at<'c>(settled: &'c [Constant], constants: &'c [Constant], position: u32) -> &'c Constant {
    let position = position as usize;
    if position < settled.len() {
        &settled[position]
    } else {
        &constants[position - settled.len()]
    }
}

impl ConstantPool {
    pub(crate) fn with(initial: impl IntoIterator<Item = Constant>) -> Self {
        let mut pool = Self::default();
        for constant in initial {
            pool.intern(&[], constant);
        }
        pool
    }

    /// The index of `constant`, appended unless an equal constant is held; `None` once the
    /// table outgrows a constant index. `settled` is the table `settle` handed out.
    pub(crate) fn intern(&mut self, settled: &[Constant], constant: Constant) -> Option<u32> {
        let Self {
            constants,
            index,
            settled: settled_count,
        } = self;
        debug_assert_eq!(settled.len(), *settled_count);
        let key = ConstantKey::from(&constant);
        let hash = constant_key_hash(key);
        if let Some(&found) = index.find(hash, |&held| {
            ConstantKey::from(at(settled, constants, held)) == key
        }) {
            return Some(found);
        }
        let position = u32::try_from(*settled_count + constants.len()).ok()?;
        constants.push(constant);
        index.insert_unique(hash, position, |&held| {
            constant_key_hash(ConstantKey::from(at(settled, constants, held)))
        });
        Some(position)
    }

    pub(crate) fn into_constants(self) -> Vec<Constant> {
        self.constants
    }

    /// The constants, for the program, and the pool that still answers their indices: a
    /// module that lowers its functions on their first calls interns them again, against
    /// the program's table.
    pub(crate) fn settle(mut self) -> (Vec<Constant>, Self) {
        // Nothing settled before: the pool's own table holds every indexed constant.
        debug_assert_eq!(self.settled, 0);
        let Self {
            constants, index, ..
        } = &mut self;
        index.shrink_to_fit(|&held| constant_key_hash(ConstantKey::from(&constants[held as usize])));
        let mut constants = std::mem::take(&mut self.constants);
        constants.shrink_to_fit();
        self.settled += constants.len();
        (constants, self)
    }

    /// The constant at `index`, `settled` being the table `settle` handed out.
    pub(crate) fn get<'c>(&'c self, settled: &'c [Constant], index: usize) -> Option<&'c Constant> {
        if index < settled.len() {
            settled.get(index)
        } else {
            self.constants.get(index - settled.len())
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.settled + self.constants.len()
    }
}
