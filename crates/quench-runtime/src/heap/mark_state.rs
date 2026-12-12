//! The state a mark walk shares: the collection phase, the mark-bit view and the visit context.
//! It also holds the object-root trace and the prototypes the last visit pushed.

use super::*;

#[inline(always)]
pub(super) fn mark_word_if_new(word: &AtomicU64, mask: u64) -> bool {
    if word.load(Ordering::Relaxed) & mask != 0 {
        return false;
    }
    word.fetch_or(mask, Ordering::Relaxed) & mask == 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum CollectionState {
    #[default]
    Idle,
    MinorMarking,
    FullMarking,
    Sweeping,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GcTraceKind {
    Collection,
    VerifyFull,
}

/// Per-object flags passed to the GC object-root callback.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectTraceFlags(u8);

impl ObjectTraceFlags {
    const PROTOTYPE_BIT: u8 = 1 << 0;
    const META_DESCRIPTOR_BIT: u8 = 1 << 1;

    #[inline(always)]
    pub const fn of(prototype: bool, meta_descriptor: bool) -> Self {
        Self((prototype as u8) | ((meta_descriptor as u8) * Self::META_DESCRIPTOR_BIT))
    }

    #[inline(always)]
    pub const fn is_prototype(self) -> bool {
        self.0 & Self::PROTOTYPE_BIT != 0
    }

    #[inline(always)]
    pub const fn has_meta_descriptor(self) -> bool {
        self.0 & Self::META_DESCRIPTOR_BIT != 0
    }
}

/// The object-root trace parallel markers call (`ParallelMarkView::mark_value`), and the
/// shapes whose roots it has already added for every holder that is no prototype: a marker
/// tests that bit inline and calls the trace only for a shape it does not hold. Empty where
/// every holder must reach the trace (owned roots, or a verifying trace).
pub(crate) struct ParallelObjectRootTrace<'a> {
    pub(crate) trace:
        &'a (dyn Fn(GcTraceKind, Value, u32, ObjectTraceFlags, &mut Vec<Value>) + Sync + 'a),
    pub(crate) seen_shapes: &'a [std::sync::atomic::AtomicU64],
    pub(crate) has_side_descriptors: bool,
}

impl ParallelObjectRootTrace<'_> {
    /// Calls the trace unless `shape`'s roots are already added and the holder needs no per-owner lookup.
    #[inline(always)]
    pub(crate) fn append(
        &self,
        kind: GcTraceKind,
        owner: Value,
        shape: u32,
        flags: ObjectTraceFlags,
        roots: &mut Vec<Value>,
    ) {
        if !flags.is_prototype()
            && !(self.has_side_descriptors && flags.has_meta_descriptor())
            && self.adds_nothing(kind, shape)
        {
            return;
        }
        (self.trace)(kind, owner, shape, flags, roots);
    }

    /// Whether the trace would add nothing for a holder of `shape` that is no prototype.
    #[inline(always)]
    pub(crate) fn adds_nothing(&self, kind: GcTraceKind, shape: u32) -> bool {
        kind != GcTraceKind::VerifyFull
            && self
                .seen_shapes
                .get(shape as usize / u64::BITS as usize)
                .is_some_and(|word| {
                    word.load(Ordering::Relaxed) & (1_u64 << (shape % u64::BITS)) != 0
                })
    }
}

impl MarkBits<'_> {
    /// Whether `value` is a heap value marked so far.
    pub(crate) fn is_marked(self, value: Value) -> bool {
        match value.heap_reference() {
            Some(HeapReference::StringRecord(id)) => match small_strings::small_string_local(id) {
                Some(local) => self.small_strings.is_marked(local),
                None => self.string_records.is_marked(id),
            },
            Some(HeapReference::LegacySlot(index)) => {
                let index = index as usize;
                self.marks
                    .get(index / u64::BITS as usize)
                    .is_some_and(|word| {
                        word.load(Ordering::Relaxed) & (1 << (index % u64::BITS as usize)) != 0
                    })
            }
            reference => record_reference_test!(self, reference, is_marked, false),
        }
    }
}

/// How much the live set grows past what the last environment-trimming full collection kept
/// before another trims (`Heap::live_at_environment_trim`): one live set, so what closures
/// over-capture since can at most double what a trimmed heap holds.
pub(super) const ENVIRONMENT_TRIM_GROWTH: pacing::Ratio = pacing::Ratio::new(1, 1);

/// The state a serial mark shares down its visit (`mark_work`, `mark_work_in_rounds`,
/// `drain_work`, `mark_value`), built once by `mark_work`: the worklist, the object-root
/// callback, the ephemeron work, the trace kind, the environment trace, and the protos the
/// last visit pushed.
pub(super) struct MarkCtx<'a, 's, R> {
    pub(super) work: &'a mut Vec<Value>,
    pub(super) object_roots: &'a mut R,
    pub(super) ephemerons: &'a mut weak::EphemeronWork,
    pub(super) trace_kind: GcTraceKind,
    pub(super) environments: &'a mut EnvironmentTrace<'s>,
    pub(super) last_proto: PushedProtos,
}

/// The prototypes a mark walk pushed last (`Heap::object_children`): two, as a walk of plain
/// objects alternates between theirs and their arrays' (V8-v7 Splay's leaves: one entry
/// missed about twice per leaf, a third of the pops of a full collection).
#[derive(Clone, Copy)]
pub(crate) struct PushedProtos(
    pub(super) [Value; PUSHED_PROTOTYPES],
    pub(super) ProtoLink,
    pub(super) [Value; PUSHED_PROTOTYPES],
);

/// The prototypes a mark walk pushes last, on each side of the walk's own alternation.
pub(super) const PUSHED_PROTOTYPES: usize = 2;

impl Default for PushedProtos {
    fn default() -> Self {
        Self(
            [Value::UNDEFINED; PUSHED_PROTOTYPES],
            ProtoLink::NULL,
            [Value::UNDEFINED; PUSHED_PROTOTYPES],
        )
    }
}

impl PushedProtos {
    /// Whether `link` is not the prototype link this walk tested last; it then becomes the
    /// last. A prototype this walk tested was pushed then (or was not a heap value), and a
    /// push need happen once per collection, so a run of objects that share a prototype
    /// decodes it once.
    #[inline(always)]
    pub(crate) fn first_link(&mut self, link: ProtoLink) -> bool {
        if link == self.1 {
            return false;
        }
        self.1 = link;
        true
    }

    /// Whether the shared edge `edge` (a function's realm, an environment's parent) is a heap
    /// value this walk did not push last as such. Closures of one realm and activations of one
    /// scope name the same few cells: each push of one already pushed costs a work-list pop
    /// that finds it marked (a closure per activation: 2 of its 8 pops, about 70 Ir).
    #[inline(always)]
    pub(crate) fn first_shared(&mut self, edge: Value) -> bool {
        if !edge.is_heap() || edge == self.2[0] || edge == self.2[1] {
            return false;
        }
        self.2 = [edge, self.2[0]];
        true
    }

    /// Whether `proto` is not one of the two pushed last; it then becomes the newest.
    #[inline(always)]
    pub(crate) fn first_push(&mut self, proto: Value) -> bool {
        if proto == self.0[0] || proto == self.0[1] {
            return false;
        }
        self.0 = [proto, self.0[0]];
        true
    }
}
