use crate::bytecode::Atom;
use crate::value::Value;

/// The well-known symbols (ECMA-262 Table 1), in their installation order on `Symbol`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WellKnownSymbol {
    AsyncDispose,
    AsyncIterator,
    Dispose,
    HasInstance,
    IsConcatSpreadable,
    Iterator,
    Match,
    MatchAll,
    Metadata,
    Replace,
    Search,
    Species,
    Split,
    ToPrimitive,
    ToStringTag,
    Unscopables,
}

impl WellKnownSymbol {
    pub(crate) const ALL: [Self; 16] = [
        Self::AsyncDispose,
        Self::AsyncIterator,
        Self::Dispose,
        Self::HasInstance,
        Self::IsConcatSpreadable,
        Self::Iterator,
        Self::Match,
        Self::MatchAll,
        Self::Metadata,
        Self::Replace,
        Self::Search,
        Self::Species,
        Self::Split,
        Self::ToPrimitive,
        Self::ToStringTag,
        Self::Unscopables,
    ];

    /// The property name on `Symbol`, indexed by discriminant (`ALL` order); the description is
    /// `Symbol.` and this name.
    const NAMES: [Atom; Self::ALL.len()] = [
        crate::vm::static_atoms::static_atom!("asyncDispose"),
        crate::vm::static_atoms::static_atom!("asyncIterator"),
        crate::vm::static_atoms::static_atom!("dispose"),
        crate::vm::static_atoms::static_atom!("hasInstance"),
        crate::vm::static_atoms::static_atom!("isConcatSpreadable"),
        crate::vm::static_atoms::static_atom!("iterator"),
        crate::vm::static_atoms::static_atom!("match"),
        crate::vm::static_atoms::static_atom!("matchAll"),
        crate::vm::static_atoms::static_atom!("metadata"),
        crate::vm::static_atoms::static_atom!("replace"),
        crate::vm::static_atoms::static_atom!("search"),
        crate::vm::static_atoms::static_atom!("species"),
        crate::vm::static_atoms::static_atom!("split"),
        crate::vm::static_atoms::static_atom!("toPrimitive"),
        crate::vm::static_atoms::static_atom!("toStringTag"),
        crate::vm::static_atoms::static_atom!("unscopables"),
    ];

    pub(crate) fn name(self) -> Atom {
        Self::NAMES[self as usize]
    }
}

/// The realm-independent well-known symbol values, one slot per `WellKnownSymbol`, empty
/// until `Symbol` is installed.
#[derive(Clone, Default)]
pub struct WellKnownSymbols(pub(super) [Option<Value>; WellKnownSymbol::ALL.len()]);

impl WellKnownSymbols {
    #[inline]
    pub fn get(&self, symbol: WellKnownSymbol) -> Option<Value> {
        self.0[symbol as usize]
    }
    pub(crate) fn insert(&mut self, symbol: WellKnownSymbol, value: Value) {
        self.0[symbol as usize] = Some(value);
    }
    /// The symbol whose `Symbol` property name is `name`.
    pub(crate) fn named(&self, name: Atom) -> Option<Value> {
        WellKnownSymbol::ALL
            .into_iter()
            .find(|symbol| symbol.name() == name)
            .and_then(|symbol| self.get(symbol))
    }
    /// The installed symbols with their names, in `WellKnownSymbol::ALL` order.
    pub(crate) fn entries(&self) -> impl Iterator<Item = (Atom, Value)> + '_ {
        WellKnownSymbol::ALL
            .into_iter()
            .filter_map(|symbol| self.get(symbol).map(|value| (symbol.name(), value)))
    }
    pub(crate) fn values(&self) -> impl Iterator<Item = Value> + '_ {
        self.0.iter().flatten().copied()
    }
    pub(crate) fn clear(&mut self) {
        self.0 = [None; WellKnownSymbol::ALL.len()];
    }
}

impl std::ops::Index<WellKnownSymbol> for WellKnownSymbols {
    type Output = Value;
    fn index(&self, symbol: WellKnownSymbol) -> &Value {
        self.0[symbol as usize]
            .as_ref()
            .expect("well-known symbols are installed with Symbol")
    }
}
