use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::CompiledProgram;
use crate::compiled_ext_traits::*;
use crate::compiled_prelude::{ProgramId, Vm};
use quench_runtime::Value;
use quench_runtime::bitset::BitSet;
use quench_runtime::tier_surface::{Cell, TableTarget};
use quench_runtime::vm::engine_types::SiteHits;
use quench_runtime::vm::engine_types::TargetHits;
use quench_runtime::vm::tier_policy::MAX_JIT_PROFILED_INDIRECT_TARGETS;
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
