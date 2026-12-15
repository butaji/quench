use crate::compiled_ext_traits::*;
use quench_emit::{FunctionBuilderContext};
use std::rc::Rc;
use crate::compiled_ext_traits::*;
use quench_runtime::vm::engine_types::SiteHits;
use std::cell::RefCell;

use crate::compiled::indirect_profile::*;

#[test]
fn hits_accumulate_per_site_and_target_in_function_order() {
    let hits = SiteHits::new(2);
    for function in [5, 3, 5, 5, 3, 9] {
        hits.note(0, function);
    }
    hits.note(1, 3);
    hits.note(7, 1);
    let sites = hits.0.borrow();
    let counts = |site: usize| {
        sites[site]
            .iter()
            .map(|t| (t.function, t.hits))
            .collect::<Vec<_>>()
    };
    assert_eq!(counts(0), [(3, 2), (5, 3), (9, 1)]);
    assert_eq!(counts(1), [(3, 1)]);
}
