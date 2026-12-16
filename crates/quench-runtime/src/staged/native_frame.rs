//! A direct call's native frame as one row every tier runs (one-frame-one-call.md F5): the push and the pop
//! the b-jit's call row and the u-jit's lane frame share, over the lane's state words.

use super::layout_offsets::{JS_STEP_BODY_TOP, JS_STEP_LANE_VALUES_TOP, JS_STEP_PLAIN_DEPTH};
use super::protocol::{BodyHeader, LaneTops, push_body_header, set_plain};
use super::region::Region;
use super::{Stage, word_bytes};

/// Where the lane's state words are, as a row reads them: words read once (`LaneTops`, the b-jit's admission),
/// or reads of the dispatch payload at each use (`PayloadTops`, the u-jit's), so a specializer keeps no
/// address live across a call.
pub trait LaneWords<S: Stage> {
    fn values_at(&self, stage: &mut S) -> S::Word;
    fn plain_at(&self, stage: &mut S) -> S::Word;
    fn body_top_at(&self, stage: &mut S) -> S::Word;
}

impl<S: Stage> LaneWords<S> for LaneTops<S::Word> {
    #[inline]
    fn values_at(&self, _stage: &mut S) -> S::Word {
        self.values_at
    }
    #[inline]
    fn plain_at(&self, _stage: &mut S) -> S::Word {
        self.plain_at
    }
    #[inline]
    fn body_top_at(&self, _stage: &mut S) -> S::Word {
        self.body_top_at
    }
}

/// The lane's state words read from the dispatch `payload` where each is used.
#[derive(Clone, Copy)]
pub struct PayloadTops<W> {
    pub payload: W,
}

impl<S: Stage> LaneWords<S> for PayloadTops<S::Word> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn values_at(&self, stage: &mut S) -> S::Word {
        stage.load_u64(
            Region::Dispatch.mutable(),
            self.payload,
            JS_STEP_LANE_VALUES_TOP as i32,
        )
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn plain_at(&self, stage: &mut S) -> S::Word {
        stage.load_u64(
            Region::Dispatch.mutable(),
            self.payload,
            JS_STEP_PLAIN_DEPTH as i32,
        )
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn body_top_at(&self, stage: &mut S) -> S::Word {
        stage.load_u64(
            Region::Dispatch.mutable(),
            self.payload,
            JS_STEP_BODY_TOP as i32,
        )
    }
}

/// Moves the values' top to `values`, through the word `tops` addresses.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn set_values<S: Stage>(stage: &mut S, tops: &impl LaneWords<S>, values: S::Word) {
    let at = tops.values_at(stage);
    stage.store_u64(Region::Dispatch.mutable(), at, 0, values);
}

/// The body table's top word moves to `depth`: one entry per plain depth (the running body of each frame).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn set_body_top<S: Stage>(stage: &mut S, tops: &impl LaneWords<S>, depth: S::Word) {
    let at = tops.body_top_at(stage);
    stage.store_u64(Region::Dispatch.mutable(), at, 0, depth);
}

/// A direct call's native frame, as every tier pushes it: the callee's header below its `window`, its body and
/// descriptor at `index` (the frame count before the push) in the lane's body, invalidation and descriptor tables, the plain
/// frames one deeper with `window` innermost, and the values' top at `next`. The receiver, captures, environment
/// and capture words are the caller's.
#[derive(Clone, Copy)]
pub struct NativeFrame<W> {
    pub window: W,
    pub header: BodyHeader<W>,
    pub body: W,
    /// The body's invalidation word address (`EntryCell::invalidation`), which the frame's return reads.
    pub invalidation: W,
    pub descriptor: W,
    pub index: W,
    pub next: W,
}

/// Where a native frame's push writes past the lane's state words: the body and descriptor tables, and the plain
/// depth word's address and the depth before the push.
#[derive(Clone, Copy)]
pub struct NativePlaces<W> {
    pub bodies: W,
    pub invalidations: W,
    pub descriptors: W,
    pub plain_at: W,
    pub depth: W,
}

/// Pushes `frame`: the one native-frame push of the b-jit's call row and the u-jit's lane frame. The header goes
/// first; `places` answers where the rest goes, which a specializer loads only then, so its addresses are not
/// live across the header's stores.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn push_native_frame<S: Stage>(
    stage: &mut S,
    tops: &impl LaneWords<S>,
    frame: NativeFrame<S::Word>,
    places: impl FnOnce(&mut S) -> NativePlaces<S::Word>,
) {
    push_body_header(stage, frame.window, frame.header);
    let NativePlaces {
        bodies,
        invalidations,
        descriptors,
        plain_at,
        depth,
    } = places(stage);
    let offset = stage.mul_imm(frame.index, word_bytes(1));
    let body_at = stage.add(bodies, offset);
    stage.store_u64(Region::Frame.mutable(), body_at, 0, frame.body);
    let invalidation_at = stage.add(invalidations, offset);
    stage.store_u64(Region::Frame.mutable(), invalidation_at, 0, frame.invalidation);
    let descriptor_at = stage.add(descriptors, offset);
    stage.store_u64(Region::Frame.mutable(), descriptor_at, 0, frame.descriptor);
    let depth = stage.add_imm(depth, 1_u64);
    set_plain(stage, plain_at, depth, frame.window);
    let top = stage.add_imm(frame.index, 1_u64);
    set_body_top(stage, tops, top);
    set_values(stage, tops, frame.next);
}

/// Pops the native frame a call pushed at `window` and `index`: where its header is still plain and NATIVE (the
/// plain depth is not 0, then the packed word keeps `frame::NATIVE_FLAG`), the plain frames return to `restore`
/// (the depth and innermost window, `None` for one less than the depth and the header's caller registers); else
/// Rust observed the frame (`LaneStack::spill_plain`, `native_frames::link_header`) and `observed`, the cold path,
/// pops it where Rust keeps it (`LaneStack::pop_observed_header`). The body top returns to `index` and the values'
/// top to `window`; the popped frame's invalidation slot (`invalidations`, at `index`) is zeroed.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn pop_native_frame<S: Stage>(
    stage: &mut S,
    tops: &impl LaneWords<S>,
    window: S::Word,
    index: S::Word,
    invalidations: S::Word,
    restore: Option<(S::Word, S::Word)>,
    observed: impl FnOnce(&mut S),
) {
    use super::frame::PLAIN_DEPTH_AT;
    let plain_at = tops.plain_at(stage);
    let depth = stage.load_u64(Region::Payload.mutable(), plain_at, PLAIN_DEPTH_AT as i32);
    let plain = stage.ne_imm(depth, 0_u64);
    stage.effect_if_both(
        plain,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| native_flag_is_set(stage, window),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| restore_plain_frames(stage, plain_at, depth, window, restore),
        observed,
    );
    set_body_top(stage, tops, index);
    clear_invalidation(stage, invalidations, index);
    set_values(stage, tops, window);
}

/// Zeroes the invalidation slot of the frame at `index` (`LaneStack::invalidation_table`) as it pops, so no index
/// reads the word of a frame that is gone.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn clear_invalidation<S: Stage>(stage: &mut S, invalidations: S::Word, index: S::Word) {
    let offset = stage.mul_imm(index, word_bytes(1));
    let at = stage.add(invalidations, offset);
    let zero = stage.imm_word(0_u64.into());
    stage.store_u64(Region::Frame.mutable(), at, 0, zero);
}

/// Whether the frame at `window` carries `NATIVE_FLAG` in its packed context word.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn native_flag_is_set<S: Stage>(stage: &mut S, window: S::Word) -> S::Cond {
    use super::frame::{CONTEXT_PACKED, NATIVE_FLAG};
    let packed = stage.load_u64(
        Region::Frame.mutable(),
        window,
        frame_word_at(CONTEXT_PACKED),
    );
    let native = stage.and_imm(packed, NATIVE_FLAG);
    stage.ne_imm(native, 0_u64)
}

/// Returns the plain frames to `restore` (depth and registers), or to one less than `depth` and the frame's caller registers.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn restore_plain_frames<S: Stage>(
    stage: &mut S,
    plain_at: S::Word,
    depth: S::Word,
    window: S::Word,
    restore: Option<(S::Word, S::Word)>,
) {
    use super::frame::CONTEXT_CALLER_REGISTERS;
    let (depth, registers) = match restore {
        Some(restore) => restore,
        None => {
            let registers = stage.load_u64(
                Region::Frame.mutable(),
                window,
                frame_word_at(CONTEXT_CALLER_REGISTERS),
            );
            (stage.add_imm(depth, u64::MAX), registers)
        }
    };
    set_plain(stage, plain_at, depth, registers);
}

/// The byte offset, below a frame's window, of the frame word at `index`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn frame_word_at(index: usize) -> i32 {
    -((index * core::mem::size_of::<u64>()) as i32)
}
