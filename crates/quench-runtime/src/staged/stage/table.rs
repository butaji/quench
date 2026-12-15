//! The process tables a staged operation addresses, and the image words an ahead image's loader
//! resolves for them.

/// The process tables an operation addresses from a base.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Table {
    /// The property arena's values, where a flat object's run starts at its position.
    PropertyValues,
    /// The object arena's records, where an object record is `base + id * OBJECT.record_size`
    /// (`staged::object::object_record_at`). The base is fixed for the heap's life.
    ObjectRecords,
    /// The array arena's records, where an array record is `base + id * NATIVE_ARRAY_LAYOUT.record_size`
    /// (`staged::elements::ArrayRecords`). The base is fixed for the heap's life.
    ArrayRecords,
    /// The extras arena's records, where an object's `ExtrasRecord` is `base + id * RECORD_SIZE`
    /// (`staged::object::extras_record`). The base is fixed for the heap's life.
    ExtrasRecords,
    /// The string arena's records, where a string record is `base + id * STRING_RECORD_SIZE`
    /// (`staged::string_length::StringRecords`). The base is fixed for the heap's life.
    StringRecords,
    /// The iterator arena's records, where an iterator record is `base + id * ITERATOR.record_size`
    /// (`staged::iteration_steps::IteratorRecords`). The base is fixed for the heap's life.
    IteratorRecords,
    /// The Map and Set arena's records, where a collection record is `base + id * NATIVE_COLLECTION_LAYOUT.record_size`
    /// (`heap::collection_record_base`). The base is fixed for the heap's life.
    CollectionRecords,
    /// The element arena's runs, where an element run is `base + id * ELEMENT_RUN_STRIDE`
    /// (`staged::elements::element_run`). The base is fixed for the heap's life.
    ElementRuns,
    /// The environment arena's runs, where an environment run is `base + id * ENVIRONMENT_RUN_STRIDE`
    /// (`staged::environment::run_header`). The base is fixed for the heap's life.
    EnvironmentRuns,
    /// The function arena's records, where a function's naming record is `base + id * FUNCTION.record_size`
    /// (`staged::naming::FunctionRecords`). The base is fixed for the heap's life.
    FunctionRecords,
    /// The Latin-1 unit arena's runs, where a run's units are `base + id` bytes
    /// (`staged::string_length::LatinUnits`). The base is fixed for the heap's life.
    LatinUnits,
    /// The wide unit arena's runs, where a run's units are `base + id * 2` bytes
    /// (`staged::string_length::WideUnits`). The base is fixed for the heap's life.
    WideUnits,
    /// The object layout table (`heap::layouts`): a record's header words at its layout id
    /// times eight. Entries never change once written.
    Layouts,
}

/// The words an ahead image's loader resolves for a prototype method read, by its holder guard
/// key (`ic::IcOp::HolderConstant`): proven when the image links, retired by the prototype-value
/// watch of the holder's exact shape (`heap::subscribe_prototype_values`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageWord {
    /// The prototype link (`ProtoLink::bits`) of the holder: the receivers whose prototype it is.
    HolderLink,
    /// The value the holder's slot holds at link.
    HolderValue,
    /// The layout id (`ProtoLink::arena_layout`) of the objects a construction makes, by a field
    /// guard key: one compare of a record's own word with it proves the exact shape, the plain
    /// arena run and the prototype link (`ic::IcOp::GuardFormed` of an `ic::SYMBOLIC_SHAPE` id).
    Layout,
}
