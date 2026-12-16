use crate::bytecode::Atom;
use crate::value::Value;

/// The hash of a symbol key rotates its value's bits this far.
const SYMBOL_HASH_ROTATE: u32 = 17;
/// A private key's atom sits above its home's bits, and a tag keeps it apart from a symbol.
const ATOM_HASH_SHIFT: u32 = 32;
const PRIVATE_HASH_TAG: u64 = 2;

/// The semantic identity of an object property key.
///
/// Ordinary shapes currently store string keys as atoms for compact
/// transitions. This type is the authority at semantic edges: symbol keys
/// cannot be confused with strings, and private names have their own
/// namespace even when display text happens to match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyKey {
    String(Atom),
    Symbol(Value),
    /// A private name: the class home whose evaluation declared it and its name, the
    /// brand (`PrivateBrand`) an object's private element is stored under. The home is a
    /// value a live shape keeps alive (`gc_value`).
    Private(Value, Atom),
}

/// One hash write per key: the shape and proof memos probe by (shape, key) on every
/// generic lookup, where a derived hash wrote the discriminant and each field in turn. Equal
/// keys write equal words; distinct keys may share one, as any hash allows.
impl std::hash::Hash for PropertyKey {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u64(match *self {
            Self::String(atom) => u64::from(atom.raw()),
            Self::Symbol(value) => value.to_bits().rotate_left(SYMBOL_HASH_ROTATE) ^ 1,
            Self::Private(home, atom) => {
                home.to_bits() ^ (u64::from(atom.raw()) << ATOM_HASH_SHIFT) ^ PRIVATE_HASH_TAG
            }
        });
    }
}

impl PropertyKey {
    #[inline]
    pub fn string(atom: Atom) -> Self {
        Self::String(atom)
    }

    #[inline]
    pub fn symbol(value: Value) -> Self {
        Self::Symbol(value)
    }

    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn private(home: Value, atom: Atom) -> Self {
        Self::Private(home, atom)
    }

    /// The key's one-word image (K-ENTRY's key32): a string's atom below `1 << 30`, a
    /// symbol's record id with bit 30 set (symbols are records, so no slot index can name one). `None` for a private name and any key outside
    /// those ranges, which the fact table does not hold.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn key32(self) -> Option<u32> {
        const SYMBOL_CLASS: u32 = 1 << 30;
        match self {
            Self::String(atom) => (atom.raw() < SYMBOL_CLASS).then_some(atom.raw()),
            Self::Symbol(value) => value
                .direct_symbol_index()
                .filter(|index| *index < SYMBOL_CLASS)
                .map(|index| index | SYMBOL_CLASS),
            Self::Private(..) => None,
        }
    }

    /// The value a shape naming this key keeps alive: a symbol key's symbol, a private
    /// name's class home.
    pub(crate) fn gc_value(self) -> Option<Value> {
        match self {
            Self::Symbol(value) | Self::Private(value, _) => Some(value),
            Self::String(_) => None,
        }
    }

    #[quench_macros::test_visible]
    pub(crate) fn symbol_value(self) -> Option<Value> {
        match self {
            Self::Symbol(value) => Some(value),
            Self::String(_) | Self::Private(..) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PropertyKey;
    use crate::bytecode::Atom;
    use crate::value::Value;

    #[test]
    fn namespaces_do_not_alias() {
        let atom = Atom::from_raw(7);
        assert_ne!(
            PropertyKey::string(atom),
            PropertyKey::private(Value::NULL, atom)
        );
        assert_ne!(
            PropertyKey::symbol(Value::number(7.0)),
            PropertyKey::string(atom)
        );
    }

    #[test]
    fn only_symbol_keys_project_back_to_values() {
        let symbol = Value::number(3.0);
        assert_eq!(PropertyKey::symbol(symbol).symbol_value(), Some(symbol));
        assert_eq!(PropertyKey::string(Atom::from_raw(3)).symbol_value(), None);
    }
}
