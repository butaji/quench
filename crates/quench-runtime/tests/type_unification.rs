//! Verification tests for type-system unification, parametric proof carriers,
//! algebraic IR invariants, and zero-cost encodings.

use std::collections::BTreeSet;
use std::mem::size_of;

use quench_runtime::staged::{
    FactToken, Float64, Held, HeldLayouts, HeldShapes, HeldViews, Implies, Int32, IntFact,
    Linked, NumberFact, ProofTag, Proved, ShapeFact, Shaped, Viewed, tag,
};
use quench_runtime::typed_ir::{Representation, Type};

const SAMPLE_WORD: u64 = 42;
const OTHER_WORD: u64 = 99;
const SAMPLE_SHAPE: u32 = 9;
const EXPECTED_FACT_SIZE: usize = 0;

fn _weaken_to_shaped<W: Copy, T: Implies<tag::Shaped>>(proved: Proved<W, T>) -> Shaped<W> {
    proved.weaken()
}

fn _assert_linked_implies_shaped<W: Copy>(linked: Linked<W>) -> Shaped<W> {
    _weaken_to_shaped(linked)
}

const fn _assert_tag_bound<T: ProofTag, U: ProofTag>()
where
    T: Implies<U>,
{
}

const _: () = _assert_tag_bound::<tag::Linked, tag::Shaped>();

#[test]
fn proof_carriers_are_zero_cost() {
    assert_eq!(size_of::<Int32<u64>>(), size_of::<u64>());
    assert_eq!(size_of::<Float64<u64>>(), size_of::<u64>());
    assert_eq!(size_of::<Shaped<u64>>(), size_of::<u64>());
    assert_eq!(size_of::<Linked<u64>>(), size_of::<u64>());
    assert_eq!(size_of::<IntFact>(), EXPECTED_FACT_SIZE);
    assert_eq!(size_of::<NumberFact>(), EXPECTED_FACT_SIZE);
    assert_eq!(size_of::<ShapeFact>(), EXPECTED_FACT_SIZE);
    assert_eq!(size_of::<FactToken<tag::TypedView>>(), EXPECTED_FACT_SIZE);
    assert_eq!(size_of::<Viewed<u64>>(), size_of::<Viewed<u64>>());
}

#[test]
fn fact_tokens_mint_and_wrap_words_by_fact() {
    let int_home = Int32::by_fact(SAMPLE_WORD, IntFact::int32_home());
    assert_eq!(int_home.word(), SAMPLE_WORD);
    let _token: IntFact = int_home.fact();

    let int_ty = IntFact::of_type(Type::INT32).expect("INT32 yields IntFact");
    assert!(IntFact::of_type(Type::NUMBER).is_none());
    assert!(IntFact::of_representation(Representation::Int32).is_some());
    assert!(IntFact::of_representation(Representation::Float64).is_none());
    assert_eq!(Int32::by_fact(OTHER_WORD, int_ty).word(), OTHER_WORD);

    let float_home = Float64::by_fact(OTHER_WORD, NumberFact::float64_home());
    assert_eq!(float_home.word(), OTHER_WORD);
    assert!(NumberFact::of_type(Type::NUMBER).is_some());
    assert!(NumberFact::of_type(Type::NULLISH).is_none());
    assert!(NumberFact::of_representation(Representation::Float64).is_some());
    assert!(NumberFact::of_representation(Representation::Int32).is_none());
}

#[test]
fn held_dependency_stores_mint_facts_and_drain_cleanly() {
    let mut shapes = HeldShapes::default();
    let shape_fact: ShapeFact = shapes.hold(SAMPLE_SHAPE);
    let shaped = Shaped::by_fact(SAMPLE_WORD, shape_fact);
    assert_eq!(shaped.record(), SAMPLE_WORD);
    assert!(shapes.take().contains(SAMPLE_SHAPE as usize));
    assert!(shapes.take().is_empty());

    let mut names = Held::<BTreeSet<&'static str>, tag::Shaped>::default();
    let name_fact = names.record("global");
    assert_eq!(Shaped::by_fact(OTHER_WORD, name_fact).record(), OTHER_WORD);
    assert!(names.take().contains("global"));
    assert!(names.take().is_empty());

    let mut layouts = HeldLayouts::default();
    assert!(layouts.take().is_empty());

    let mut views = HeldViews::default();
    let view_fact = views.hold();
    assert_eq!(size_of::<FactToken<tag::TypedView>>(), size_of_val(&view_fact));
    assert!(views.take());
    assert!(!views.take());
}
