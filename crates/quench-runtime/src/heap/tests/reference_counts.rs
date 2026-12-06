//! Heap and collector tests: reference counts.

use super::*;
use std::collections::{HashMap, HashSet};

#[test]
fn reference_counts_match_the_heap_references_after_each_collection() {
    for seed in 1..=24_u64 {
        let mut next = random_stream(seed);
        let mut heap = Heap::new();
        // Two-slot objects keep their values inline; four-slot ones in an arena run.
        heap.register_property_shape(1, 2, None);
        heap.register_property_shape(2, 4, None);
        heap.set_rc(true);
        let mut fields: HashMap<Value, Vec<Value>> = HashMap::new();
        let roots: Vec<Value> = (0..3)
            .map(|index| make_node(&mut heap, &mut fields, index == 0))
            .collect();
        for step in 0..600 {
            let mut now: Vec<Value> = reachable(&roots, &fields).into_iter().collect();
            now.sort_by_key(|value| value.to_bits());
            match next(8) {
                0 | 1 => grow_graph(&mut heap, &mut fields, &mut next, &now),
                2..=5 => rewrite_field(&mut heap, &mut fields, &mut next, &now),
                full => {
                    let full_collection = full == 7 && next(4) == 0;
                    collect_and_check(&mut heap, &roots, &mut fields, full_collection, seed, step);
                }
            }
        }
    }
}

/// Adds a node, stores it in a live owner's slot, and stores a live node in the new node's
/// first slot.
fn grow_graph(
    heap: &mut Heap,
    fields: &mut HashMap<Value, Vec<Value>>,
    next: &mut impl FnMut(usize) -> usize,
    now: &[Value],
) {
    let node = make_node(heap, fields, next(3) == 0);
    let owner = now[next(now.len())];
    let slot = next(fields[&owner].len());
    store_field(heap, fields, owner, slot, node);
    store_field(heap, fields, node, 0, now[next(now.len())]);
}

/// Stores a live node, or null, in a slot of a live owner.
fn rewrite_field(
    heap: &mut Heap,
    fields: &mut HashMap<Value, Vec<Value>>,
    next: &mut impl FnMut(usize) -> usize,
    now: &[Value],
) {
    let owner = now[next(now.len())];
    let slot = next(fields[&owner].len());
    let value = if next(3) == 0 {
        Value::NULL
    } else {
        now[next(now.len())]
    };
    store_field(heap, fields, owner, slot, value);
}

/// Collects from `roots`, fully or minor, then checks the counts against the model.
fn collect_and_check(
    heap: &mut Heap,
    roots: &[Value],
    fields: &mut HashMap<Value, Vec<Value>>,
    full: bool,
    seed: u64,
    step: usize,
) {
    if full {
        heap.collect(roots.iter().copied());
    } else {
        collect_minor(heap, roots.iter().copied());
    }
    check_after_collection(heap, roots, fields, seed, step);
}

/// A deterministic stream of indices below a bound, seeded by `seed`.
fn random_stream(seed: u64) -> impl FnMut(usize) -> usize {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % bound as u64) as usize
    }
}

/// The nodes reachable from `roots` through `fields`.
fn reachable(roots: &[Value], fields: &HashMap<Value, Vec<Value>>) -> HashSet<Value> {
    let (mut seen, mut stack) = (HashSet::new(), roots.to_vec());
    while let Some(node) = stack.pop() {
        if node.is_heap() && seen.insert(node) {
            stack.extend(fields.get(&node).into_iter().flatten().copied());
        }
    }
    seen
}

/// A two-slot node, or a four-slot one when `wide`, with its fields null.
fn make_node(heap: &mut Heap, fields: &mut HashMap<Value, Vec<Value>>, wide: bool) -> Value {
    let node = if wide {
        heap.alloc_object_with_properties(Value::NULL, 2, &[Value::NULL; 4])
    } else {
        heap.alloc_object_pair(Value::NULL, 1, Value::NULL, Value::NULL)
    };
    fields.insert(node, vec![Value::NULL; if wide { 4 } else { 2 }]);
    node
}

/// Stores `value` at `slot` of `node`, in the heap and in the model.
fn store_field(
    heap: &mut Heap,
    fields: &mut HashMap<Value, Vec<Value>>,
    node: Value,
    slot: usize,
    value: Value,
) {
    heap.property_set(node, slot, value);
    fields.get_mut(&node).unwrap()[slot] = value;
}

/// After a collection: every reachable node is live and holds its fields, and the counts match
/// the references the live records hold.
fn check_after_collection(
    heap: &Heap,
    roots: &[Value],
    fields: &mut HashMap<Value, Vec<Value>>,
    seed: u64,
    step: usize,
) {
    let live = reachable(roots, fields);
    for &node in &live {
        assert!(
            heap.is_live(node),
            "seed {seed} step {step}: a reachable node was freed"
        );
        let object = heap.object(node).unwrap();
        for (slot, &value) in fields[&node].iter().enumerate() {
            assert_eq!(
                heap.property_get(object, slot),
                Some(value),
                "seed {seed} step {step}"
            );
        }
    }
    fields.retain(|node, _| live.contains(node));
    let mismatches = heap.rc_mismatches();
    assert!(
        mismatches.is_empty(),
        "seed {seed} step {step}: counts differ from references: {mismatches:?}"
    );
}
