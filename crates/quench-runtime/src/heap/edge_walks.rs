//! The edges a record contributes to a mark walk: object, environment, array and function children.

use super::collection_entries::CollectionArenas;
use super::*;

impl Heap {
    /// Push the values `object` keeps alive. Objects that share a prototype push it once:
    /// `last_proto`, the prototypes pushed last in this walk, are already on the work list or
    /// marked, so a second push would only be popped again.
    #[inline(always)]
    pub(super) fn object_children(
        owner: Value,
        object: &Object,
        properties: &ValueArena,
        extras: &ExtrasArena,
        element_arena: &ElementArena,
        work: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) {
        Self::object_children_marking(
            owner,
            object,
            properties,
            extras,
            element_arena,
            |_, _, _| false,
            work,
            object_roots,
            trace_kind,
            last_proto,
        );
    }

    /// `object_children`, marking each inline string value through `mark_string` where the
    /// trace finds it (`Heap::mark_leaf`), as an array's string elements are: a string's only
    /// edges are its parts, which `mark_string` marks too, so it never enters the work list
    /// (V8-v7 Splay: a string per leaf object, a sixth of a full collection's pops).
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    pub(super) fn object_children_marking(
        owner: Value,
        object: &Object,
        properties: &ValueArena,
        extras: &ExtrasArena,
        element_arena: &ElementArena,
        mut mark_leaf: impl FnMut(Value, &mut Vec<Value>, &mut PushedProtos) -> bool,
        work: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) {
        // The common object: inline values, no extras, tested by link and narrow code before any
        // decoding. One loop takes either kind of inline values, so `mark_leaf` is inlined once.
        let inline = if let Some((link, narrows)) = object.plain_inline_trace() {
            if last_proto.first_link(link) {
                Self::push_fresh_prototype(last_proto, link.prototype(), work);
            }
            object_roots(trace_kind, owner, object.shape(), false, work);
            Some(narrows.map(|narrow| {
                if Value::narrow_is_heap(narrow) {
                    Value::from_narrow(narrow)
                } else {
                    Value::UNDEFINED
                }
            }))
        } else {
            Self::push_extras_roots(owner, object, extras, element_arena, work, object_roots, trace_kind, last_proto);
            object.inline_properties(extras)
        };
        if let Some(values) = inline {
            Self::push_inline_values(values, work, &mut mark_leaf, last_proto);
        } else {
            properties.append_heap_references(object.properties(extras), work);
        }
    }

    /// The roots of an object the inline walk does not take: its prototype, its shape roots and
    /// the values its extras hold (`object_children_marking`'s extras branch).
    pub(super) fn push_extras_roots(
        owner: Value,
        object: &Object,
        extras: &ExtrasArena,
        element_arena: &ElementArena,
        work: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) {
        Self::push_fresh_prototype(last_proto, object.proto(), work);
        object_roots(
            trace_kind,
            owner,
            object.shape(),
            object.was_used_as_prototype(extras),
            work,
        );
        object.visit_extras_roots(extras, |value| work.push(value));
        // An array's elements are its walk's own (`array_children`); any other object keeps
        // its indexed store in its extras, so only this branch reaches one.
        if !object.is_array() {
            Self::push_heap_elements(object.elements(extras), element_arena, work, &mut |value, work| {
                work.push(value);
            });
        }
    }

    /// Pushes a prototype the walk did not push last (`PushedProtos::first_push`), when it is a heap value.
    #[inline]
    pub(super) fn push_fresh_prototype(
        last_proto: &mut PushedProtos,
        proto: Value,
        work: &mut Vec<Value>,
    ) {
        if proto.is_heap() && last_proto.first_push(proto) {
            work.push(proto);
        }
    }

    /// Pushes each inline value of an object that is a heap value and not deleted, unless
    /// `mark_leaf` marks it where the trace finds it (`object_children_marking`).
    pub(super) fn push_inline_values(
        values: impl IntoIterator<Item = Value>,
        work: &mut Vec<Value>,
        mark_leaf: &mut impl FnMut(Value, &mut Vec<Value>, &mut PushedProtos) -> bool,
        last_proto: &mut PushedProtos,
    ) {
        for value in values {
            if value.is_heap() && !value.is_deleted() && !mark_leaf(value, work, last_proto) {
                work.push(value);
            }
        }
    }

    /// An environment's edges: its parent (once per run of siblings), the heap values of its
    /// slots, and its scope's dynamic bindings and `with` objects.
    #[inline(always)]
    pub(crate) fn environment_children(
        environment: &EnvironmentRecord,
        work: &mut Vec<Value>,
        last_proto: &mut PushedProtos,
    ) {
        let EnvironmentRecord {
            parent,
            slots,
            scope,
            ..
        } = environment;
        if last_proto.first_shared(*parent) {
            work.push(*parent);
        }
        // Only heap values are edges: a slot's number or `undefined` costs a pop.
        slots.extend_heap_roots(work);
        let (dynamic_bindings, with_objects) = (scope.dynamic_bindings(), scope.with_objects());
        match dynamic_bindings {
            EnvironmentBindings::Owned(bindings) => {
                work.extend(bindings.iter().map(|(_, value)| *value));
            }
            EnvironmentBindings::Shared(owner) => work.push(*owner),
        }
        work.extend(with_objects.iter().copied());
    }

    /// A direct Array record traces its object part, then its heap-valued elements.
    // Inlined into each mark visit, as the serial mark had it: left to its heuristics, LLVM
    // calls it from `collect_with_object_roots`, which cachegrind measured at more instructions.
    #[inline(always)]
    pub(super) fn array_children(
        owner: Value,
        array: &ArrayObject,
        properties: &ValueArena,
        extras: &ExtrasArena,
        element_arena: &ElementArena,
        mut mark_string: impl FnMut(RecordId) -> bool,
        work: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) {
        Self::object_children(
            owner,
            array,
            properties,
            extras,
            element_arena,
            work,
            object_roots,
            trace_kind,
            last_proto,
        );
        let mut last = Value::UNDEFINED;
        let mut push = |value: Value, work: &mut Vec<Value>| {
            if value != last && !Self::mark_leaf(&mut mark_string, value) {
                work.push(value);
            }
            last = value;
        };
        Self::push_array_elements(array, extras, element_arena, work, &mut push);
    }

    #[inline]
    fn push_array_elements(
        array: &ArrayObject,
        extras: &ExtrasArena,
        element_arena: &ElementArena,
        work: &mut Vec<Value>,
        mut push: impl FnMut(Value, &mut Vec<Value>),
    ) {
        if array.is_inline_elements() {
            Self::push_inline_heap_elements(array, work, &mut push);
            return;
        }
        let elements = array.elements(extras);
        // The count of non-int32 values is kept per backing: none means no element to scan.
        if elements.holds_only_int32(element_arena) || elements.double_values(element_arena).is_some()
        {
            return;
        }
        // A run of one value (an array filled with one object or function) pushes it once:
        // a pushed value is marked before the collection ends, and each repeat cost a pop.
        Self::push_heap_elements(elements, element_arena, work, &mut push);
    }

    fn push_inline_heap_elements(
        array: &ArrayObject,
        work: &mut Vec<Value>,
        push: &mut impl FnMut(Value, &mut Vec<Value>),
    ) {
        for word in array.inline_narrow_elements() {
            if Value::narrow_is_heap(word) {
                push(Value::from_narrow(word), work);
            }
        }
    }

    /// Pushes each heap value an array's elements hold, in order, through `push` (`array_children`).
    pub(super) fn push_heap_elements(
        elements: &ArrayElements,
        element_arena: &ElementArena,
        work: &mut Vec<Value>,
        push: &mut impl FnMut(Value, &mut Vec<Value>),
    ) {
        if let Some(values) = elements.wide_values(element_arena) {
            for &value in values {
                if value.is_heap() {
                    push(value, work);
                }
            }
        } else if let Some(words) = elements.narrow_words(element_arena) {
            for &word in words {
                if Value::narrow_is_heap(word) {
                    push(Value::from_narrow(word), work);
                }
            }
        } else {
            for value in elements.iter(element_arena) {
                if value.is_heap() {
                    push(value, work);
                }
            }
        }
    }

    /// Marks `value` where the trace finds it, through `mark_string`, when it is a string, and
    /// says whether it was one. A string holds no heap edges, so marking it is the whole visit
    /// (`mark_value`): an array of strings adds nothing to the mark stack, which had held a
    /// value per element at the heap's peak (V8-v7 RegExp: 141 KiB). Profiling builds leave
    /// every value to `mark_value`, which counts each visit.
    #[inline]
    pub(super) fn mark_leaf(mark_string: &mut impl FnMut(RecordId) -> bool, value: Value) -> bool {
        let Some(record_id) = value.direct_string_index() else {
            return false;
        };
        mark_string(record_id)
    }
    /// A Map's or Set's edges besides its object: its keys and values, or its values.
    #[inline]
    pub(super) fn collection_edges(
        arenas: &CollectionArenas,
        entries: &CollectionStorage,
        work: &mut Vec<Value>,
    ) {
        match entries {
            CollectionStorage::Map(entries) => work.extend(
                EntriesView::<(Value, Value)>::new(arenas, *entries)
                    .iter()
                    .flat_map(|(key, value)| [key, value]),
            ),
            CollectionStorage::Set(entries) => {
                work.extend(EntriesView::<Value>::new(arenas, *entries).iter())
            }
        }
    }
    /// A function's edges: its object (with any realm override), and its closure environment.
    // Inlined into each mark visit, as `array_children`.
    #[inline(always)]
    pub(super) fn function_children(
        owner: Value,
        function: &FunctionRecord,
        properties: &ValueArena,
        extras: &ExtrasArena,
        element_arena: &ElementArena,
        work: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) {
        Self::object_children(
            owner,
            &function.object,
            properties,
            extras,
            element_arena,
            work,
            object_roots,
            trace_kind,
            last_proto,
        );
        // The environment edge is the caller's (`EnvironmentTrace::closure`). The realm edge is
        // the object's extras (`visit_extras_roots`) when overridden, and the main realm is a root.
    }
}
