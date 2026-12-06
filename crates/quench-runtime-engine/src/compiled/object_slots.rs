//! Physical own-data projections shared by native region consumers.
//!
//! An exact logical shape does not establish its storage encoding. Discharge
//! that separate obligation and the complete slot range once, then use fixed
//! displacements. Layout proofs never freeze writable property contents.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::machine::{Binary, Lane, MachineScalar, Relation, Unary};
use quench_runtime::tier_surface::PlainPropertyStorage;

/// The stage whose residual `staged` operations that address no arena emit into `builder`.
pub(crate) fn emit<'a, 'b>(builder: &'a mut FunctionBuilder<'b>) -> Emit<'a, 'b> {
    Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
    }
}

pub(crate) use quench_runtime::vm::engine_types::NativeFieldLoad;

/// The widest span of shape ids one shape-set guard tests by bitset, in 64-bit words
/// (`shape_in_set`); a wider set compares each shape.
const SHAPE_SET_WORDS: usize = 8;
const SHAPE_SET_WORD_BITS: u32 = u64::BITS;

/// Whether the 32-bit header word `shape` is one of `shapes` (sorted, non-empty): one
/// compare for one shape, a range check and a bit of a constant bitset over the span the
/// shapes cover, else a compare per shape. Flag bits above the shape id put a header outside
/// every span.
pub(crate) fn shape_in_set(
    builder: &mut FunctionBuilder<'_>,
    shape: ir::Value,
    shapes: &[u32],
) -> ir::Value {
    let (low, high) = (shapes[0], shapes[shapes.len() - 1]);
    let span = u64::from(high - low) + 1;
    if shapes.len() == 1 || span > SHAPE_SET_WORDS as u64 * u64::from(SHAPE_SET_WORD_BITS) {
        return any_shape_compare(builder, shape, shapes);
    }
    bitset_membership(builder, shape, shapes, low, span)
}

/// `shape` compared equal to each of `shapes` (non-empty), the comparisons or-ed together.
fn any_shape_compare(
    builder: &mut FunctionBuilder<'_>,
    shape: ir::Value,
    shapes: &[u32],
) -> ir::Value {
    let mut tests = shapes
        .iter()
        .map(|&known| emit(builder).raw_compare_imm(Relation::Equal, shape, i64::from(known)));
    let first = tests.next().expect("a shape set is non-empty");
    let rest: Vec<_> = tests.collect();
    rest.into_iter().fold(first, |any, test| {
        emit(builder).raw_binary(Binary::Or, any, test)
    })
}

/// `shape` within the `span` of shape ids from `low` that `shapes` covers, and a bit of the
/// constant bitset of those `shapes` at its offset.
fn bitset_membership(
    builder: &mut FunctionBuilder<'_>,
    shape: ir::Value,
    shapes: &[u32],
    low: u32,
    span: u64,
) -> ir::Value {
    let mut words = [0_u64; SHAPE_SET_WORDS];
    for &known in shapes {
        let offset = known - low;
        words[(offset / SHAPE_SET_WORD_BITS) as usize] |= 1 << (offset % SHAPE_SET_WORD_BITS);
    }
    let used = span.div_ceil(u64::from(SHAPE_SET_WORD_BITS)) as usize;
    let offset = emit(builder).raw_binary_imm(Binary::Add, shape, -i64::from(low));
    let in_span = emit(builder).raw_compare_imm(Relation::UnsignedLess, offset, span as i64);
    let offset = emit(builder).raw_unary(Unary::ZeroExtend(Lane::I64), offset);
    let index = emit(builder).raw_binary_imm(
        Binary::ShiftRightUnsigned,
        offset,
        i64::from(SHAPE_SET_WORD_BITS.trailing_zeros()),
    );
    let mut word = emit(builder).raw_const(Lane::I64, words[used - 1] as i64);
    for (position, &bits) in words[..used - 1].iter().enumerate().rev() {
        let here = emit(builder).raw_compare_imm(Relation::Equal, index, position as i64);
        let bits = emit(builder).raw_const(Lane::I64, bits as i64);
        word = emit(builder).raw_select(here, bits, word);
    }
    let bit = emit(builder).raw_binary_imm(Binary::And, offset, i64::from(SHAPE_SET_WORD_BITS - 1));
    let bit = emit(builder).raw_binary(Binary::ShiftRightUnsigned, word, bit);
    let bit = emit(builder).raw_binary_imm(Binary::And, bit, 1);
    let member = emit(builder).raw_compare_imm(Relation::NotEqual, bit, 0);
    emit(builder).raw_binary(Binary::And, in_span, member)
}

pub(crate) use quench_runtime::vm::engine_types::InheritedConstant;

#[quench_macros::ext(InheritedConstantOps1)]
impl InheritedConstant {
    /// The chains the values were read through, one per value.
    pub(crate) fn chains(
        &self,
    ) -> impl Iterator<Item = quench_runtime::code_dependencies::PrototypeChain> + '_ {
        self.values()
            .iter()
            .zip(self.depths)
            .map(
                |((link, _), depth)| quench_runtime::code_dependencies::PrototypeChain {
                    link: *link,
                    depth,
                },
            )
    }
}

#[quench_macros::ext(NativeFieldLoadOps1)]
impl NativeFieldLoad {
    /// Whether a read of it proves its receiver a direct object of its shape: an own slot of
    /// a shape no function record held. A guessed shape proves nothing (`guessed`).
    pub(crate) fn own_direct(self) -> bool {
        self.holder.is_none() && !self.function_shape && !self.guessed()
    }

    /// Whether the shape is an ahead image's guess (`ic::SYMBOLIC_SHAPE`), never an observation:
    /// its miss asks the VM's caches and goes on, so no fact of the receiver follows from it, and
    /// its id is a symbol only the guard itself emits.
    pub(crate) fn guessed(self) -> bool {
        self.shape & quench_runtime::staged::ic::SYMBOLIC_SHAPE != 0
    }

    /// Whether this is an ahead image's guess of the own slot of a construction that keeps its values
    /// in a plain arena run (more fields than inline storage holds): its guard compares the record's
    /// layout id with the one the loader resolves (`ImageWord::Layout`, `symbols::guarded_layout`).
    pub(crate) fn image_layout(self) -> bool {
        self.guessed()
            && self.holder.is_none()
            && self.storage.is_none()
            && !self.raw_double
            && self.storage_len
                > quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.inline_property_count
    }

    /// Whether this is an ahead image's guess that reads its slot as one class, the class every store
    /// of the field writes (`aot_image::symbols::GuardAccess::read`), under the slot's dependency.
    pub(crate) fn closed_typed(self) -> bool {
        self.guessed() && self.holder.is_none() && self.ty != quench_runtime::typed_ir::Type::ANY
    }

    pub(crate) fn slot_dependency(
        self,
    ) -> Option<quench_runtime::code_dependencies::SlotDependency> {
        use quench_runtime::typed_ir::Type;
        (self.ty != Type::ANY && self.ty != Type::NEVER).then_some(
            quench_runtime::code_dependencies::SlotDependency {
                shape: self.holder.unwrap_or(self.shape),
                slot: self.slot,
                ty: self.ty,
            },
        )
    }

    /// Whether a miss of a site's `loads` asks the VM's caches before it leaves: a slot held
    /// by the immediate prototype proves only that prototype, where a deeper holder's read
    /// may answer, and a polymorphic site's other receivers may be cached. A monomorphic
    /// site's inherited constant proves its value exactly; its miss leaves. An ahead image's
    /// shape (`ic::SYMBOLIC_SHAPE`) is the closed world's guess, never an observation: its miss
    /// asks the caches, so a wrong guess costs a compare, never a leave, unless the guess reads its
    /// slot as one class (`closed_typed`), whose miss leaves so the value keeps the class.
    pub(crate) fn probes_misses(loads: &[Self]) -> bool {
        if loads
            .iter()
            .any(|load| load.guessed() && !load.closed_typed() && !load.image_layout())
        {
            return true;
        }
        match loads {
            [load] => load.holder.is_some() && load.inherited.is_none(),
            loads => loads.iter().any(|load| load.holder.is_some()),
        }
    }
    pub(crate) fn valid(self) -> bool {
        self.shape & quench_runtime::value_vec::DICTIONARY_STORAGE == 0
            && usize::from(self.slot) < self.storage_len
            && (self.storage != Some(PlainPropertyStorage::PackedInline)
                || self.storage_len
                    <= quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.inline_property_count)
    }
}

#[cfg(test)]
mod tests;

pub(crate) mod emit;
pub(crate) use emit::Emit;
