//! Proof-carrying SSA values for Cranelift regions.
//!
//! Each wrapper carries a compile-time proof that cannot be forged outside this module (private
//! inner fields). Consumers that require a proven integer, float, table shape, or reactive stable
//! fact accept these types directly instead of raw `ir::Value`, so re-checking a proven fact is a
//! compile-time error rather than a runtime cost.

use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData, types};

use crate::clif::cx::{Cx, FLOAT_BELOW, Fact, Kind, Known, Reg};
use crate::hash::FastMap;
use crate::value::{PAYLOAD_BITS, PAYLOAD_MASK, TAG_INT};

/// Shift from a `Value` word's payload to its NaN-box tag.
const TAG_SHIFT: i64 = PAYLOAD_BITS as i64;
/// The upper 16-bit integer tag mask shifted into position.
const INT_TAG_BITS: i64 = (TAG_INT << PAYLOAD_BITS) as i64;

/// A boxed `Value` word proven to carry `TAG_INT`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntWord(ir::Value);

impl IntWord {
    pub fn word(self) -> ir::Value {
        self.0
    }

    pub fn from_fact(word: ir::Value, fact: Fact) -> Option<Self> {
        (fact == Fact::INT).then_some(Self(word))
    }
}

/// An unboxed `i64` integer payload derived from a proven `IntWord` or signed integer op.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnboxedInt(ir::Value);

impl UnboxedInt {
    pub fn raw(self) -> ir::Value {
        self.0
    }
}

/// A boxed `Value` word proven to be an IEEE-754 float (`bits < FLOAT_BELOW`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatWord(ir::Value);

impl FloatWord {
    pub fn word(self) -> ir::Value {
        self.0
    }

    pub fn from_fact(word: ir::Value, fact: Fact) -> Option<Self> {
        (fact.kind() == Some(Kind::Float)).then_some(Self(word))
    }
}

/// An unboxed `f64` value derived from a proven `FloatWord` or float op.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnboxedFloat(ir::Value);

impl UnboxedFloat {
    pub fn raw(self) -> ir::Value {
        self.0
    }
}

/// A permanent table `Shape` pointer proven valid for a table word on this path.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapeProof(usize);

impl ShapeProof {
    pub fn addr(self) -> usize {
        self.0
    }
}

/// A boxed `Value` word proven to be a `Table` of a specific permanent `Shape`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableWord {
    word: ir::Value,
    shape: ShapeProof,
}

impl TableWord {
    pub fn word(self) -> ir::Value {
        self.word
    }

    pub fn shape(self) -> ShapeProof {
        self.shape
    }

    pub fn from_known(word: ir::Value, known: &Known) -> Option<Self> {
        known.shapes.get(&word).map(|&s| Self { word, shape: ShapeProof(s) })
    }
}

/// What a reactive proof is invalidated by (`vm/depend.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepKind {
    /// A cell specialized to a fact (`vm/depend.rs::Dep::Cell`), reverted on holder write.
    Cell,
    /// A shape transition invalidating cached field offsets.
    Shape,
}

/// A stable fact backed by a reactive invalidation watch: zero runtime guard emitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepProof<T> {
    val: T,
    dep: DepKind,
}

impl<T> DepProof<T> {
    pub fn new(val: T, dep: DepKind) -> Self {
        Self { val, dep }
    }

    pub fn get(self) -> T {
        self.val
    }

    pub fn dep(self) -> DepKind {
        self.dep
    }
}

/// Unified proof-carrying value lattice for a region path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypedVal {
    Unknown(ir::Value),
    Int { word: IntWord, raw: Option<UnboxedInt> },
    Float { word: FloatWord, raw: Option<UnboxedFloat> },
    Table(TableWord),
}

impl TypedVal {
    /// Classifies `word` using everything `known` has already proven — zero instructions emitted.
    pub fn from_known(word: ir::Value, known: &Known) -> Self {
        if let Some(tw) = TableWord::from_known(word, known) {
            return Self::Table(tw);
        }
        if let Some(&fact) = known.facts.get(&word) {
            if let Some(iw) = IntWord::from_fact(word, fact) {
                return Self::Int { word: iw, raw: known.unboxed_int.get(&word).copied() };
            }
            if let Some(fw) = FloatWord::from_fact(word, fact) {
                return Self::Float { word: fw, raw: known.unboxed_float.get(&word).copied() };
            }
        }
        Self::Unknown(word)
    }

    pub fn word(self) -> ir::Value {
        match self {
            Self::Unknown(w) => w,
            Self::Int { word, .. } => word.word(),
            Self::Float { word, .. } => word.word(),
            Self::Table(t) => t.word(),
        }
    }

    pub fn fact(self) -> Option<Fact> {
        match self {
            Self::Int { .. } => Some(Fact::INT),
            Self::Float { .. } => Some(Fact::Below(FLOAT_BELOW)),
            Self::Table(_) => Some(Fact::Tag(crate::value::TAG_TABLE)),
            Self::Unknown(_) => None,
        }
    }

    pub fn reg(self) -> Option<Reg> {
        match self {
            Self::Int { .. } => Some(Reg::Kind(Kind::Int)),
            Self::Float { .. } => Some(Reg::Kind(Kind::Float)),
            Self::Table(t) => Some(Reg::Table(t.shape().addr())),
            Self::Unknown(_) => None,
        }
    }
}

/// Checks `Known` for an existing `IntWord` proof; never emits a guard.
pub fn known_int(cx: &Cx<'_, '_>, v: ir::Value) -> Option<IntWord> {
    cx.fact(v).and_then(|f| IntWord::from_fact(v, f))
}

/// Checks `Known` for an existing `FloatWord` proof; never emits a guard.
pub fn known_float(cx: &Cx<'_, '_>, v: ir::Value) -> Option<FloatWord> {
    cx.fact(v).and_then(|f| FloatWord::from_fact(v, f))
}

/// Checks `Known` for an existing `TableWord` proof; never emits a guard.
pub fn known_table(cx: &Cx<'_, '_>, v: ir::Value) -> Option<TableWord> {
    TableWord::from_known(v, &cx.known)
}

/// Mints a `ShapeProof` when a region branch proves `word` has `shape`.
pub fn mint_table(cx: &mut Cx<'_, '_>, word: ir::Value, shape: usize) -> TableWord {
    cx.known.shapes.insert(word, shape);
    TableWord { word, shape: ShapeProof(shape) }
}

/// Unboxes a proven `IntWord` to its signed `i64` payload, reusing any cached `UnboxedInt`.
pub fn unbox_int(cx: &mut Cx<'_, '_>, iw: IntWord) -> UnboxedInt {
    if let Some(&raw) = cx.known.unboxed_int.get(&iw.word()) {
        return raw;
    }
    let payload = cx.b.ins().band_imm_s(iw.word(), PAYLOAD_MASK as i64);
    let raw = cx.b.ins().ishl_imm_s(payload, 16);
    let raw = cx.b.ins().sshr_imm_s(raw, 16);
    let u = UnboxedInt(raw);
    cx.known.unboxed_int.insert(iw.word(), u);
    cx.known.boxed_int.insert(raw, iw);
    u
}

/// Boxes an `UnboxedInt` back to a tagged `IntWord`, reusing any cached `IntWord`.
pub fn box_int(cx: &mut Cx<'_, '_>, raw: UnboxedInt) -> IntWord {
    if let Some(&iw) = cx.known.boxed_int.get(&raw.raw()) {
        return iw;
    }
    let payload = cx.b.ins().band_imm_s(raw.raw(), PAYLOAD_MASK as i64);
    let word = cx.b.ins().bor_imm_s(payload, INT_TAG_BITS);
    let iw = IntWord(word);
    cx.known.facts.insert(word, Fact::INT);
    cx.known.boxed_int.insert(raw.raw(), iw);
    cx.known.unboxed_int.insert(word, raw);
    iw
}

/// Unboxes a proven `FloatWord` to an `f64`, reusing any cached `UnboxedFloat`.
pub fn unbox_float(cx: &mut Cx<'_, '_>, fw: FloatWord) -> UnboxedFloat {
    if let Some(&raw) = cx.known.unboxed_float.get(&fw.word()) {
        return raw;
    }
    let raw = cx.b.ins().bitcast(types::F64, MemFlagsData::trusted(), fw.word());
    let u = UnboxedFloat(raw);
    cx.known.unboxed_float.insert(fw.word(), u);
    cx.known.boxed_float.insert(raw, fw);
    u
}

/// Boxes an `UnboxedFloat` back to a `FloatWord`, reusing any cached `FloatWord`.
pub fn box_float(cx: &mut Cx<'_, '_>, raw: UnboxedFloat) -> FloatWord {
    if let Some(&fw) = cx.known.boxed_float.get(&raw.raw()) {
        return fw;
    }
    let word = cx.b.ins().bitcast(types::I64, MemFlagsData::trusted(), raw.raw());
    let fw = FloatWord(word);
    cx.known.facts.insert(word, Fact::Below(FLOAT_BELOW));
    cx.known.boxed_float.insert(raw.raw(), fw);
    cx.known.unboxed_float.insert(word, raw);
    fw
}

/// Intersects two proof caches at a control-flow join.
pub fn meet_map<V: Copy + Eq>(a: &FastMap<ir::Value, V>, b: &FastMap<ir::Value, V>) -> FastMap<ir::Value, V> {
    a.iter().filter(|(k, v)| b.get(k) == Some(v)).map(|(&k, &v)| (k, v)).collect()
}

/// Records an `IntWord` <-> `UnboxedInt` pair when `word = bor(payload, INT_TAG_BITS)` is emitted.
pub fn record_boxed_int(known: &mut Known, word: ir::Value, payload: ir::Value) {
    let iw = IntWord(word);
    let raw = UnboxedInt(payload);
    known.facts.insert(word, Fact::INT);
    known.unboxed_int.insert(word, raw);
    known.boxed_int.insert(payload, iw);
}

/// Records a `FloatWord` <-> `UnboxedFloat` pair when `bitcast` is emitted.
pub fn record_float_bitcast(known: &mut Known, word: ir::Value, raw: ir::Value) {
    let fw = FloatWord(word);
    let uf = UnboxedFloat(raw);
    known.facts.insert(word, Fact::Below(FLOAT_BELOW));
    known.unboxed_float.insert(word, uf);
    known.boxed_float.insert(raw, fw);
}

/// Re-exports `TAG_SHIFT` for callers that inspect tag extraction without repeating magic bits.
pub const fn tag_shift() -> i64 {
    TAG_SHIFT
}
