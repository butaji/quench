//! A run's state: the entry facts, the bases' spans and the recurrences' values.
use super::*;

/// A base array's storage for the run (`Heap::array_storage_span`).
#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub base: Value,
    /// The first element: a `Value` of a record array, or of a typed array's kind.
    pub values: *mut Value,
    pub readable: usize,
    pub writable: usize,
    /// A typed array's element kind, and its buffer's bytes (which other views may share).
    pub typed: Option<(TypedArrayKind, (usize, usize))>,
    /// An array's double backing: its words are f64 bits, a hole `Value::DELETED`'s word.
    pub double: bool,
    /// Whether this tagged array admits direct unlogged immediate writes into holes.
    pub holes_writable: bool,
    /// Logical element index of physical slot 0 (`1` for 1-based arrays, `0` otherwise).
    pub origin: i64,
}

const NO_SPAN: Span = Span {
    base: Value::UNDEFINED,
    values: std::ptr::null_mut(),
    readable: 0,
    writable: 0,
    typed: None,
    double: false,
    holes_writable: false,
    origin: 0,
};

/// A run's state: the entry facts and the recurrences' current values.
pub(crate) struct State {
    pub scalars: [f64; SLOTS],
    /// Each affine value's index at the run's first iteration.
    pub firsts: [i64; SLOTS],
    /// Each affine value's step per iteration.
    pub steps: [i64; SLOTS],
    pub spans: [Span; MAX_BASES],
    pub phis: [f64; SLOTS],
    /// Direct non-heap or f64 store words validated once at entry (`StoreValue::Immediate`/`Register`).
    pub store_words: [u64; SLOTS],
    /// The written registers' values at the last committed iteration: recurrences, then temps.
    pub finals: [f64; 2 * SLOTS],
    pub trip: u64,
    pub limit: u64,
    pub chunk: usize,
    pub carried_scalar: bool,
    pub exact_ok: (u32, u32),
}

#[quench_macros::ext(StateOps1)]
impl State {
    pub(crate) const EMPTY: Self = Self {
        scalars: [0.0; SLOTS],
        firsts: [0; SLOTS],
        steps: [0; SLOTS],
        spans: [NO_SPAN; MAX_BASES],
        phis: [0.0; SLOTS],
        store_words: [0; SLOTS],
        finals: [0.0; 2 * SLOTS],
        trip: 0,
        limit: 0,
        chunk: CHUNK,
        carried_scalar: false,
        exact_ok: (u32::MAX, u32::MAX),
    };
}
