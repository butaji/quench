//! The shape trace of a collection: the mark callback's read-only view of the shape table, the
//! attributes and roots of each shape's chain, and the mark bits set per shape.

use super::*;

/// Parallel GC readers need only the immutable shape transition metadata.
/// `Shape` also contains `Cell` and `OnceCell` caches, which this view never
/// reads or mutates while workers are active.
pub(super) struct ParallelShapeTrace<'a> {
    pub(super) shapes: *const Shape,
    pub(super) shape_count: usize,
    pub(super) accessors: &'a [ShapeAccessors],
    pub(super) marked_shapes: &'a [AtomicU64],
    pub(super) marked_constructor_shapes: &'a [AtomicU64],
    pub(super) constructors: &'a [Value],
    pub(super) owned_roots: &'a OwnedRoots,
    pub(super) owned_root_filter: OwnedRootFilter,
    pub(super) side_descriptors: &'a FxHashMap<Value, Value>,
    pub(super) proto_default_descriptors: &'a FxHashMap<Value, Value>,
    _shape_borrow: std::marker::PhantomData<&'a [Shape]>,
}

// SAFETY: the shape vector is immutable for the duration of collection, and
// `append_shape_roots` reads only `parent`, `transition` and an owned dictionary's
// already-initialized lookup index, never initializing or mutating a cache. All shared bitmap updates are atomic; owned roots
// are read-only. The trace object cannot outlive the joined worker scope.
unsafe impl Send for ParallelShapeTrace<'_> {}
// SAFETY: same immutable-metadata contract as the Send implementation.
unsafe impl Sync for ParallelShapeTrace<'_> {}

impl ParallelShapeTrace<'_> {
    /// The mark callback sees every reachable object's shape, including shapes
    /// without symbol or accessor roots. Sweep needs no per-object shape list.
    /// Read the bitmap only after the mark workers have joined.
    pub(super) fn live_shapes(&self) -> Vec<u32> {
        let mut shapes = Vec::new();
        for (word_index, word) in self.marked_shapes.iter().enumerate() {
            let mut marked = word.load(Ordering::Relaxed);
            while marked != 0 {
                let bit = marked.trailing_zeros() as usize;
                shapes.push((word_index * u64::BITS as usize + bit) as u32);
                marked &= marked - 1;
            }
        }
        shapes
    }

    /// Whether this call first sets `mask` in `bits[word]`; always when verifying.
    fn first_to_set(bits: &[AtomicU64], word: usize, mask: u64, verify: bool) -> bool {
        verify
            || (bits[word].load(Ordering::Relaxed) & mask == 0
                && bits[word].fetch_or(mask, Ordering::Relaxed) & mask == 0)
    }

    /// A shape's first-reached edges: symbol and accessor keys, and its base constructor.
    #[inline(never)]
    pub(super) fn append_shape_edges(
        &self,
        trace_kind: GcTraceKind,
        shape: u32,
        prototype: bool,
        roots: &mut Vec<Value>,
    ) {
        let (index, verify, mask) = (
            shape as usize,
            trace_kind == GcTraceKind::VerifyFull,
            1_u64 << (shape % u64::BITS),
        );
        let word = index / u64::BITS as usize;
        // SAFETY: the shape table is borrowed immutably until all workers join.
        let shapes = unsafe { std::slice::from_raw_parts(self.shapes, self.shape_count) };
        if Self::first_to_set(self.marked_shapes, word, mask, verify)
            && shapes[index].facts.may_have_gc_roots()
        {
            append_shape_roots(shapes, self.accessors, shape, roots);
        }
        // A prototype no longer owns its base constructor; its trace bit stays separate.
        let constructor = self.constructors[index];
        if !prototype
            && Self::first_to_set(self.marked_constructor_shapes, word, mask, verify)
            && !constructor.is_undefined()
        {
            roots.push(constructor);
        }
    }
}

pub(super) fn chain_shape_attributes(
    shapes: &[Shape],
    shape: u32,
) -> Vec<Option<(property_key::PropertyKey, ShapeAttributes)>> {
    // Both vectors are sized exactly: collections call this for every rooted shape.
    let ancestors = || std::iter::successors(Some(shape), |&id| shapes[id as usize].parent());
    let mut chain = Vec::with_capacity(ancestors().count());
    chain.extend(ancestors());
    chain.reverse();

    let mut entries = Vec::with_capacity(shapes[shape as usize].storage_len());
    for id in chain {
        match shapes[id as usize].transition {
            ShapeTransition::Add {
                key, attributes, ..
            } => {
                entries.push(Some((key, attributes.shape())));
            }
            ShapeTransition::Delete { slot, .. } => {
                if let Some(entry) = entries.get_mut(slot as usize) {
                    *entry = None;
                }
            }
            ShapeTransition::Descriptor { slot, attributes } => {
                if let Some(Some((_, current))) = entries.get_mut(slot as usize) {
                    *current = attributes;
                }
            }
            ShapeTransition::Vacant => entries.push(None),
            ShapeTransition::Root
            | ShapeTransition::FunctionName { .. }
            | ShapeTransition::FunctionNameReconfigured
            | ShapeTransition::FunctionLengthReconfigured
            | ShapeTransition::Constructed { .. }
            | ShapeTransition::Dictionary { .. } => {}
        }
    }
    entries
}

fn append_shape_roots(
    shapes: &[Shape],
    accessors: &[ShapeAccessors],
    shape: u32,
    roots: &mut Vec<Value>,
) {
    roots.extend(
        active_shape_attributes(shapes, shape)
            .into_iter()
            .flatten()
            .flat_map(|(key, attributes)| {
                // Slot-held accessors (a getter, a pair cell) are traced with their object's slots.
                let (getter, setter) = attributes.functions(accessors, || (None, None));
                key.gc_value()
                    .into_iter()
                    .chain([getter, setter].into_iter().flatten())
            }),
    );
}

/// The read-only view of the shapes a collection traces.
pub(super) fn shape_trace_of<'a>(
    shapes: &'a [Shape],
    accessors: &'a [ShapeAccessors],
    constructors: &'a [Value],
    marked_shapes: &'a [AtomicU64],
    marked_constructor_shapes: &'a [AtomicU64],
    owned_roots: &'a OwnedRoots,
    (side_descriptors, proto_default_descriptors): (
        &'a FxHashMap<Value, Value>,
        &'a FxHashMap<Value, Value>,
    ),
) -> ParallelShapeTrace<'a> {
    ParallelShapeTrace {
        shapes: shapes.as_ptr(),
        shape_count: shapes.len(),
        accessors,
        marked_shapes,
        marked_constructor_shapes,
        constructors,
        owned_roots,
        owned_root_filter: OwnedRootFilter::new(owned_roots),
        side_descriptors,
        proto_default_descriptors,
        _shape_borrow: std::marker::PhantomData,
    }
}

impl Vm {
    /// The mark bits of the shape table and of its constructor edges, one bit per shape, and the
    /// constructor table extended to the shape table's length.
    pub(super) fn prepare_shape_marks(&mut self) -> (Vec<AtomicU64>, Vec<AtomicU64>) {
        let shape_count = self.shapes.len();
        let shape_word_count = shape_count.div_ceil(u64::BITS as usize);
        let marked_shape_bits = (0..shape_word_count)
            .map(|_| AtomicU64::new(0))
            .collect::<Vec<_>>();
        let marked_constructor_shape_bits = (0..shape_word_count)
            .map(|_| AtomicU64::new(0))
            .collect::<Vec<_>>();
        let constructors = &mut self.shape.constructors;
        for shape in &self.shapes[constructors.len()..] {
            let constructor = match shape.transition {
                ShapeTransition::Constructed { constructor, .. } => constructor,
                _ => shape
                    .parent()
                    .map(|parent| constructors[parent as usize])
                    .unwrap_or(Value::UNDEFINED),
            };
            constructors.push(constructor);
        }
        (marked_shape_bits, marked_constructor_shape_bits)
    }
}
