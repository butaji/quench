//! Shape table and shape proofs of a Vm.

use super::*;

/// The shape table and the shape-keyed records that describe each shape's layout.
#[quench_macros::test_visible]
pub struct ShapeState {
    pub(super) shapes: Vec<Shape>,
    /// Each shape's constructor (`ShapeTransition::Constructed` on its chain), derived for
    /// the shapes created since the last collection: a shape's parent precedes it, so a
    /// collection extends this instead of walking every shape. Reset with the shape table.
    pub(super) shape_constructors: Vec<Value>,
    /// The getters and setters of shapes' accessor descriptors (`ShapeAttributes`).
    pub(super) shape_accessors: Vec<ShapeAccessors>,
    pub(super) transitions: shape_transitions::ShapeTransitionIndex,
    /// Under reference counts: the shapes whose edges are pinned (`Heap::rc_pin`), and the
    /// heap's pin epoch they were pinned in.
    pub(super) rc_pinned_shapes: usize,
    pub(super) rc_pin_epoch: u64,
    pub(super) object_shapes: site_table::CacheSiteTable<u32>,
    /// The shapes of a complete data and accessor property descriptor object
    /// (`Vm::property_descriptor_object`), indexed by `accessor`; derived from shapes, so
    /// field-cache invalidation clears them.
    pub(super) descriptor_shapes: [Option<u32>; 2],
    /// The field slots of the descriptor shape `ToPropertyDescriptor` last read
    /// (`object_descriptors::DescriptorLayout`); derived from shapes.
    pub(super) descriptor_layout: Option<object_descriptors::DescriptorLayout>,
    /// The shapes an ordinary closure's own properties step through, without and with a
    /// `prototype` (`construction::ClosureShapes`); derived from shapes, so field-cache
    /// invalidation clears it.
    pub(super) closure_shapes: [Option<construction::ClosureShapes>; 2],
    /// The shape a promise's resolving function's own `length` and `name` reach
    /// (`Vm::native_with_realm`); derived from shapes, so field-cache invalidation clears it.
    pub(super) resolver_function_shape: Option<u32>,
    /// The shapes a bound function's own `length` and `name` and its environment's target,
    /// receiver and bound values reach (`Vm::bind_function`), the first one's adds recorded;
    /// derived from shapes, so field-cache invalidation clears it.
    pub(super) bound_function_shape: Option<(u32, u32)>,
    /// `Vm::constructed_shape` answers; cleared by every collection.
    pub(super) constructed_shapes:
        [provenance::ConstructedShape; provenance::CONSTRUCTED_SHAPE_ENTRIES],
    /// The host's object templates (`object_template`), indexed by their ids.
    pub(super) object_templates: Vec<object_template::ObjectTemplate>,
    pub(super) function_name_shapes: provenance::FunctionNameShapes,
    pub(super) shape_slot_memo: shape_memo::ShapeSlotMemo,
    pub(super) shape_attribute_memo: shape_memo::ShapeAttributeMemo,
    pub(super) plain_copy_shapes: shape_memo::PlainCopyShapeMemo,
    pub(super) plain_assign_shapes: shape_memo::PlainAssignShapeMemo,
    /// The shapes an empty target takes when it adopts a plain source (`adopt_source_shape`).
    pub(super) adopted_shapes: shape_memo::AdoptedShapeMemo,
    /// The final shapes of host records, by their names list (`create_embedding_record`).
    pub(super) embedding_record_shapes: FxHashMap<usize, u32>,
}

impl ShapeState {
    pub(super) fn new() -> Self {
        Self {
            shapes: Shape::table(),
            shape_constructors: Vec::new(),
            shape_accessors: Vec::new(),
            transitions: Default::default(),
            rc_pinned_shapes: 0,
            rc_pin_epoch: u64::MAX,
            object_shapes: Default::default(),
            descriptor_shapes: [None; DESCRIPTOR_SHAPE_SLOTS],
            descriptor_layout: None,
            closure_shapes: [None; CLOSURE_SHAPE_SLOTS],
            resolver_function_shape: None,
            bound_function_shape: None,
            constructed_shapes: [provenance::ConstructedShape::EMPTY;
                provenance::CONSTRUCTED_SHAPE_ENTRIES],
            object_templates: Vec::new(),
            function_name_shapes: Default::default(),
            shape_slot_memo: Default::default(),
            shape_attribute_memo: Default::default(),
            plain_copy_shapes: Default::default(),
            plain_assign_shapes: Default::default(),
            adopted_shapes: Default::default(),
            embedding_record_shapes: Default::default(),
        }
    }
}

/// Proofs about shapes, prototype chains and receivers that later lookups read instead of re-deriving.
#[quench_macros::test_visible]
pub struct ShapeProofs {
    /// The geometry accessors typed array reads resolve to (`typed_array_geometry_read`).
    pub(super) typed_array_geometry: typed_array::TypedArrayGeometryProofs,
    pub(super) symbol_write_proofs: symbol_write_proof::SymbolWriteProofs,
    pub(super) symbol_load_proofs: symbol_load_proof::SymbolLoadProofs,
    /// Lane private-name sites' homes (`private_site_home`).
    pub private_site_homes: private_site_home::PrivateSiteHomes,
    /// The classes evaluated once and the private names they own, whose sites each meet one
    /// home for good, so a receiver shape alone proves the brand (`Vm::note_class_evaluation`).
    pub private_classes: private_site_home::PrivateClasses,
    /// An array shape with no own `@@iterator` (`Vm::array_iteration_intact`).
    pub(super) array_iteration_shape: Option<u32>,
    /// A Set or Map shape with no own `@@iterator` (`Vm::intact_iteration_kind`).
    pub(super) collection_iteration_shape: Option<u32>,
    pub(super) array_species_proof: Option<array::ArraySpeciesProof>,
    /// An array shape no `@@isConcatSpreadable` reaches, while the cell of `Array.prototype`
    /// and `Object.prototype` holds (`Vm::concat_spreadable_absent`).
    pub(super) concat_spreadable_proof: Option<(u32, crate::heap::ChainCell)>,
    pub(super) species_slot_proof: std::cell::Cell<Option<object_get::SpeciesSlotProof>>,
    /// That an iterator prototype's chain lacks a name (`Vm::iterator_lacks_property`): the
    /// prototype, the name (`PropertyKey::key32`) and the cell of the chain it was proved over.
    pub(super) iterator_absence_proof:
        std::cell::Cell<Option<(Value, u32, crate::heap::ChainCell)>>,
    /// That a realm's `%Object.prototype%` chain lacks `then` (`Vm::then_absence_proved`): the
    /// prototype and the cell of the chain it was proved over.
    pub(super) then_absence_proof: Option<(Value, crate::heap::ChainCell)>,
    /// The last proof that a promise's species constructor is `%Promise%` (`promise_species_proved`).
    pub(super) promise_species_proof: std::cell::RefCell<Option<promise::PromiseSpeciesProof>>,
    /// The `then` a resolution read from promises of one layout (`Vm::memoized_resolution_then`).
    pub(super) promise_then_memo: std::cell::RefCell<Option<promise::PromiseThenMemo>>,
    /// `Vm::preshape_receiver` answers: the constant or declared layout a construction
    /// allocates its receiver in; cleared by every collection and with the heap.
    pub(super) preshaped_receivers: lazy_table::LazyEntries<
        preshaped_receiver::PreshapedReceiver,
        { preshaped_receiver::PRESHAPED_RECEIVER_ENTRIES },
    >,
    /// What constructions' receivers reach, per `new.target` (`Vm::preshape_receiver`'s slack
    /// tracking); kept across collections, which restart its sampling.
    pub(super) learned_receivers: lazy_table::LazyEntries<
        preshaped_receiver::LearnedReceiver,
        { preshaped_receiver::LEARNED_RECEIVER_ENTRIES },
    >,
    /// Non-dictionary constructor shapes verified to have no own `@@hasInstance` and a
    /// data `prototype` at the paired slot, direct-mapped by shape; derived from shapes, so
    /// field-cache invalidation clears them.
    pub(super) instanceof_constructor_layouts:
        [Option<(u32, usize)>; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
    /// Constructor prototypes (a subclass's parent constructor, `%TypedArray%`) proved to
    /// inherit the native `@@hasInstance` (`Vm::inherits_native_has_instance`), each with the
    /// cell of the chain its proof read (`Vm::chain_cell`): the proof marks every link of the
    /// chain a prototype, so a change to one, or its death, retires it. Direct-mapped by the
    /// holder's cell.
    pub(super) instanceof_inheriting_holders:
        [Option<(Value, crate::heap::ChainCell)>; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
    /// Per constructor, direct-mapped by its cell, the link of its `prototype` object while
    /// a watch on its values and layout holds, and the cell of the chain it inherits
    /// `@@hasInstance` through (`Vm::proved_instanceof`).
    pub(super) instanceof_proofs: [(
        Value,
        crate::heap::ProtoLink,
        Option<(crate::heap::PrototypeValueWatch, crate::heap::ChainCell)>,
    ); INSTANCEOF_CONSTRUCTOR_LAYOUTS],
    /// An object verified to hold the native `Function.prototype[@@hasInstance]` as a
    /// non-writable, non-configurable data property, which it then holds for its lifetime;
    /// rooted so the identity stays meaningful. `Value::NULL` when none.
    pub(super) instanceof_has_instance_holder: Value,
    /// `instanceof_has_instance_holder` as a prototype link (`ProtoLink::of`), set with it,
    /// so the steady `instanceof` compares a constructor's link undecoded.
    pub(super) instanceof_has_instance_link: ProtoLink,
    /// What `key in object` answered of receiver shapes and keys (`in_presence`), direct-mapped; derived from
    /// shapes, so field-cache invalidation clears it.
    pub(super) in_presences: [Option<in_presence::InPresence>; in_presence::IN_PRESENCES],
    /// The parts of a recorded closure that depend on its function and realm alone
    /// (`construction::ClosureTemplate`); derived from shapes, so field-cache invalidation
    /// clears it.
    pub(super) closure_templates:
        lazy_table::LazyEntries<Option<construction::ClosureTemplate>, CLOSURE_TEMPLATES>,
    /// The header of an iterator result `{ value, done }` (`Vm::iterator_result`) and the
    /// prototype it was derived for; derived from shapes, so field-cache invalidation clears it.
    pub(super) iterator_result_header: Option<(Value, crate::heap::InlineObjectHeader)>,
    /// The one `{ value, done }` result a lane iterator step reuses (`Vm::reused_iterator_result`),
    /// `undefined` until the first; cleared with `iterator_result_header`.
    pub(super) reused_iterator_result: Value,
    /// The one `[key, value]` pair a for-of step over entries reuses when the step's value goes
    /// only to an array pattern (`Vm::iterator_item_value`), `undefined` until the first;
    /// cleared with `reused_iterator_result`.
    pub(super) shared_entry_pair: Value,
    /// Whether the entry step running now may yield `shared_entry_pair`
    /// (`iterator_step_reads_miss`).
    pub(super) share_entry_pair: bool,
    /// A spent await state no reaction, job or continuation names, which the next await
    /// arms instead of allocating one (`Vm::armed_await_state`); `undefined` when there is
    /// none. A root, so it outlives collections; cleared with the heap it belongs to.
    pub(super) spare_await_state: Value,
}

impl ShapeProofs {
    pub(super) fn new() -> Self {
        Self {
            typed_array_geometry: Default::default(),
            symbol_write_proofs: Default::default(),
            symbol_load_proofs: Default::default(),
            private_site_homes: Default::default(),
            private_classes: Default::default(),
            array_iteration_shape: None,
            collection_iteration_shape: None,
            array_species_proof: None,
            concat_spreadable_proof: None,
            species_slot_proof: Default::default(),
            iterator_absence_proof: Default::default(),
            then_absence_proof: None,
            promise_species_proof: Default::default(),
            promise_then_memo: Default::default(),
            preshaped_receivers: lazy_table::LazyEntries::new(
                preshaped_receiver::PreshapedReceiver::EMPTY,
            ),
            learned_receivers: lazy_table::LazyEntries::new(
                preshaped_receiver::LearnedReceiver::EMPTY,
            ),
            instanceof_constructor_layouts: [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
            instanceof_inheriting_holders: [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
            instanceof_proofs: std::array::from_fn(|_| {
                (Value::UNDEFINED, crate::heap::ProtoLink::NULL, None)
            }),
            instanceof_has_instance_holder: Value::NULL,
            instanceof_has_instance_link: crate::heap::ProtoLink::NULL,
            in_presences: [None; in_presence::IN_PRESENCES],
            closure_templates: lazy_table::LazyEntries::new(None),
            iterator_result_header: None,
            reused_iterator_result: Value::UNDEFINED,
            shared_entry_pair: Value::UNDEFINED,
            share_entry_pair: false,
            spare_await_state: Value::UNDEFINED,
        }
    }
}
