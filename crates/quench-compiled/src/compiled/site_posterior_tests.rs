use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::tier_policy::{SPECULATION, Tiers};

use crate::compiled::site_posterior::*;
use crate::compiled::tier_policy::TierRows;

fn evidence(hits: u32, misses: u32) -> SiteEvidence {
    SiteEvidence { hits, misses }
}

#[test]
fn break_even_lies_between_certain_loss_and_certain_gain() {
    assert!(break_even() > 0.5 && break_even() < 1.0);
}

#[test]
fn a_clean_warm_site_speculates() {
    assert!(evidence(400, 0).speculates());
}

#[test]
fn a_site_with_no_evidence_does_not() {
    assert!(!evidence(0, 0).speculates());
    assert!(!evidence(10, 0).speculates());
}

#[test]
fn more_misses_lower_the_quantile() {
    assert!(evidence(400, 1).lower_quantile() > evidence(400, 8).lower_quantile());
    assert!(!evidence(400, 12).speculates());
}

#[test]
fn more_hits_raise_the_quantile() {
    assert!(evidence(4000, 8).lower_quantile() > evidence(400, 8).lower_quantile());
}

#[test]
fn leaves_and_extra_shapes_count_as_misses() {
    assert_eq!(SiteEvidence::of(TierRows::Measured.table(), 3, 1).misses, 3);
    assert_eq!(SiteEvidence::of(TierRows::Measured.table(), 0, 3).misses, 2);
    assert!(!SiteEvidence::of(TierRows::Measured.table(), u8::MAX, 1).speculates());
}
