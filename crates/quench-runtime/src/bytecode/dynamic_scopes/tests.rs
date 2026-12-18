use super::*;
use std::cell::Cell;

#[test]
fn projections_match_parent_walks_in_every_three_record_graph() {
    // Independent of record order, including disconnected roots and cycles.
    for graph in 0..64 {
        let parent = |id: usize| match (graph >> (2 * id)) & 3usize {
            3 => None,
            p => Some(p),
        };
        let above = |id| std::iter::successors(Some(id), |&p| parent(p)).take(3);
        for bindings in 0..8usize {
            for lookups in 0..8usize {
                let binds = |id| bindings & (1usize << id) != 0;
                let lookup = |id| lookups & (1usize << id) != 0;
                let dynamic = |id| lookup(id) || above(id).any(binds);
                let (owners, reachable) =
                    DynamicScopes::derive(3, parent, binds, lookup).into_layout();
                for id in 0..3 {
                    let owner = (0..3).any(|p| dynamic(p) && above(p).any(|a| a == id));
                    assert_eq!(owners.contains(id), owner);
                    assert_eq!(reachable.contains(id), owner || above(id).any(dynamic));
                }
            }
        }
    }
}

#[test]
fn deep_chain_visits_linearly_and_inherited_bindings_need_no_scan() {
    const COUNT: usize = 4097;
    let visits = Cell::new(0);
    let parent = |id: usize| {
        visits.set(visits.get() + 1);
        (id + 1 < COUNT).then_some(id + 1)
    };
    let scopes = DynamicScopes::derive(COUNT, parent, |id| id == COUNT - 1, |_| {
        panic!("a binding site already implies dynamic access")
    });
    let (owners, reachable) = scopes.into_layout();
    assert!((0..COUNT).all(|id| owners.contains(id) && reachable.contains(id)));
    assert!(visits.get() <= 5 * COUNT);
}
