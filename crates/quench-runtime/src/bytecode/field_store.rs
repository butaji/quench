use super::{Op, Register, Traits, WideInstruction};

/// Where a named field store finds its receiver: field B's register, or the frame's `this`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreReceiver {
    Register,
    This,
}

/// A named field store's receiver and whether a rejected write throws. The opcode table owns
/// this, so the interpreter and every tier decode a store from one definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldStore {
    pub receiver: StoreReceiver,
    pub strict: bool,
}

/// Strictness pairs per receiver: a register receiver's pair, then `this`'s pair.
const STORES_PER_RECEIVER: usize = 2;
/// Every receiver and strictness pair, each with its own encoding.
const FIELD_STORE_COUNT: usize = 2 * STORES_PER_RECEIVER;

impl FieldStore {
    const fn index(self) -> usize {
        let receiver = match self.receiver {
            StoreReceiver::Register => 0,
            StoreReceiver::This => 1,
        };
        receiver * STORES_PER_RECEIVER + self.strict as usize
    }
}

// The catalog must give exactly one encoding to every receiver and strictness pair.
const FIELD_STORES: [Op; FIELD_STORE_COUNT] = {
    let mut stores = [None; FIELD_STORE_COUNT];
    let mut index = 0;
    while let Some(op) = Op::from_index(index) {
        if let Some(store) = op.field_store() {
            assert!(stores[store.index()].is_none(), "duplicate field store");
            stores[store.index()] = Some(op);
        }
        index += 1;
    }
    let [Some(a), Some(b), Some(c), Some(d)] = stores else {
        panic!("missing field store")
    };
    [a, b, c, d]
};

impl Op {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn field_store(self) -> Option<FieldStore> {
        if !self.is_field_store() {
            return None;
        }
        let receiver = if self.traits().has(Traits::FIELD_STORE_THIS) {
            StoreReceiver::This
        } else {
            StoreReceiver::Register
        };
        Some(FieldStore {
            receiver,
            strict: self.traits().has(Traits::FIELD_STORE_STRICT),
        })
    }

    /// The named field store of `store`'s receiver and strictness: `field_store`'s inverse, found in the
    /// catalog, so a rewrite that changes a store's receiver names no opcode.
    pub const fn field_store_with(store: FieldStore) -> Op {
        FIELD_STORES[store.index()]
    }

    /// Whether this is a strict named field store (`SetFieldStrict`, `SetThisFieldStrict`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn is_strict_field_store(self) -> bool {
        matches!(self.field_store(), Some(FieldStore { strict: true, .. }))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn is_field_store(self) -> bool {
        self.traits().has(Traits::FIELD_STORE)
    }

    /// Whether this reads or stores a named field (`GetField` or a field store).
    pub(crate) const fn is_named_field_access(self) -> bool {
        self.traits().has(Traits::FIELD_LEAF) || self.is_field_store()
    }
}

impl WideInstruction {
    /// A named field store's receiver register, or `None` for a store to `this` or an
    /// instruction that is no field store.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn field_store_register(self) -> Option<Register> {
        match self.op().field_store()?.receiver {
            StoreReceiver::Register => Some(self.register_b()),
            StoreReceiver::This => None,
        }
    }

    /// Whether this is a named field store to the frame's `this`.
    pub fn stores_to_this(self) -> bool {
        self.op()
            .field_store()
            .is_some_and(|store| store.receiver == StoreReceiver::This)
    }
}
