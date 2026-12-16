//! `step` taken apart by operation kind (`step_apart`): one out-of-line instance of `step_of` per kind, for a tier
//! that runs every operation through one call site. Inlined there, the whole of `step` was one 367 KB function
//! (`compiled::lane_region::Lowering::step_with`, the u-jit's lowering), compiled by one LLVM thread on every edit to
//! any staged rule; apart, an edit recompiles the kinds whose arms reach it, spread over `SHARDS` codegen units.
use crate::staged::op_kind::KindGroup;
use super::operation::kind;
use super::*;

/// The shard instance of every kind, in kind order: `shard_table!(S, F; KIND_MARKERS...)`, the list
/// `for_each_kind_marker` generates from the variants. A variant's `cfg` is not applied to its element.
macro_rules! shard_table {
    ($stage:ty, $frame:ty; $($(#[$cfg:meta])* $kind:ident)*) => {
        const { &[$(shard::<kind::kind_types::$kind, $stage, $frame>()),*] }
    };
}

/// `step` for any operation, as the out-of-line `step_of` instance of its kind.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_apart<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let kinds: &[fn(&mut S, &mut F, Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control>] = kind::for_each_kind_marker!(
        shard_table S, F;
    );
    kinds[usize::from(operation.kind()) - 1](stage, frame, operation)
}

/// Kind `K`'s instance, in shard module of its kind number (`K`'s lowest bit) mod `SHARDS`: instances of one generic function share a codegen unit.
const fn shard<K: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>()
-> fn(&mut S, &mut F, Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control> {
    let steps: [fn(&mut S, &mut F, Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control>;
        SHARDS as usize] = [
        s0::step::<K, S, F>,
        s1::step::<K, S, F>,
        s2::step::<K, S, F>,
        s3::step::<K, S, F>,
        s4::step::<K, S, F>,
        s5::step::<K, S, F>,
        s6::step::<K, S, F>,
        s7::step::<K, S, F>,
    ];
    steps[(K::MASK.trailing_zeros() % SHARDS as u32) as usize]
}

const SHARDS: u8 = 8;

macro_rules! shards { ($($shard:ident)*) => { $(mod $shard {
    use super::*;
    #[inline(never)]
    pub(super) fn step<K: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(stage: &mut S, frame: &mut F, operation: Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control> {
        super::step_of::<K, S, F>(stage, frame, operation)
    }
})* }; }
shards!(s0 s1 s2 s3 s4 s5 s6 s7);
