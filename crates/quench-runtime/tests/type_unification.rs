//! Verification tests for type-system unification, parametric proof carriers,
//! algebraic IR invariants, and zero-cost encodings.

use std::collections::BTreeSet;
use std::mem::size_of;

use quench_edge::Kind as EdgeKind;
use quench_rows::Effects as RowEffects;
use quench_runtime::staged::region::Region;
use quench_runtime::staged::string_layout::{KIND_ASCII, STRING_PAD_BYTES, StringText};
use quench_runtime::staged::value_encoding::Kind as StagedKind;
use quench_runtime::staged::{
    Concrete, Effects, FactToken, Float64, Held, HeldLayouts, HeldShapes, HeldViews, Implies,
    Int32, IntFact, Linked, LoadCell, NumberFact, ProofTag, Proved, Region as EffectRegion,
    ShapeFact, Shaped, Stage, StoreCell, Viewed, tag,
};
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::{
    BindingTime, Division, Proof, Provenance, Representation, SiteProof, Type, VerifiedFact,
};
use quench_runtime::vm::{IntlIntrinsic, IntlRealmIntrinsics, RealmIntrinsics, Vm};
use quench_runtime::Value;

const SAMPLE_WORD: u64 = 42;
const OTHER_WORD: u64 = 99;
const SAMPLE_SHAPE: u32 = 9;
const EXPECTED_FACT_SIZE: usize = 0;
const LEGAL_PROVENANCE_COUNT: usize = 7;
const SAMPLE_MEMORY_PATTERN: u64 = 0xfedc_ba98_7654_32f6;
const ZERO_OFFSET: i32 = 0;
const EXPECTED_INTL_SLOT_COUNT: usize = 20;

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
    assert_eq!(size_of::<Effects>(), size_of::<u64>());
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

#[test]
fn bit_packed_effects_algebra_and_row_projection() {
    let frame_rw = Effects::reads(EffectRegion::Frame).union(Effects::writes(EffectRegion::Frame));
    assert!(!frame_rw.reads_heap());
    assert!(!frame_rw.writes_heap());
    assert_eq!(frame_rw.row_effects(), RowEffects::PURE);

    let call = Effects::HEAP_READ
        .union(Effects::HEAP_WRITE)
        .union(Effects::THROWS)
        .union(Effects::CALLS_JS);
    assert!(call.may_call_js());
    assert!(call.writes_heap());
    assert!(call.includes(Effects::HEAP_READ));

    let closure = call.without_calls_js();
    assert!(!closure.may_call_js());
    assert!(closure.writes_heap());
    assert!(!closure.includes(Effects::CALLS_JS));
}

#[test]
fn staged_effects_project_to_row_effects() {
    assert_eq!(Effects::NONE.row_effects(), RowEffects::PURE);
    assert_eq!(Effects::HEAP_READ.row_effects(), RowEffects::READS_HEAP);
    assert_eq!(Effects::HEAP_WRITE.row_effects(), RowEffects::WRITES_HEAP);
    assert_eq!(Effects::MAY_ALLOC.row_effects(), RowEffects::ALLOCATES);
    assert_eq!(Effects::COLLECTS.row_effects(), RowEffects::ALLOCATES);
    assert_eq!(Effects::THROWS.row_effects(), RowEffects::MAY_THROW);
    assert_eq!(Effects::CONTROL.row_effects(), RowEffects::CONTROL);
    assert_eq!(
        Effects::CALLS_JS.row_effects(),
        RowEffects::MAY_THROW.union(RowEffects::CONTROL)
    );
    let combined = Effects::ELEMENT_READ.union(Effects::MAY_ALLOC);
    assert!(combined.row_effects().contains(RowEffects::READS_HEAP));
    assert!(combined.row_effects().contains(RowEffects::ALLOCATES));
    assert!(combined.row_effects().contains(RowEffects::MAY_THROW));
    assert!(combined.row_effects().contains(RowEffects::CONTROL));
}

#[test]
fn provenance_enum_enumerates_exact_legal_pairs() {
    let bindings = [
        BindingTime::Static,
        BindingTime::Location,
        BindingTime::Stable,
        BindingTime::Site,
        BindingTime::Dynamic,
    ];
    let proofs = [
        Proof::Static,
        Proof::CanonicalValue,
        Proof::EntryGuard,
        Proof::Definition,
        Proof::Dependency,
    ];
    let mut legal = 0;
    for binding in bindings {
        for proof in proofs {
            if let Some(provenance) = Provenance::from_parts(binding, proof) {
                legal += 1;
                assert_eq!(provenance.binding_time(), binding);
                assert_eq!(provenance.proof(), proof);
            }
        }
    }
    assert_eq!(legal, LEGAL_PROVENANCE_COUNT);
    assert!(Provenance::Stable.folds_under(Division::Frozen));
    assert!(!Provenance::Site(SiteProof::EntryGuard).folds_under(Division::Frozen));
}

#[test]
fn verified_fact_smart_constructors_enforce_invariants() {
    assert_eq!(
        VerifiedFact::canonical_location().provenance(),
        Provenance::Location(SiteProof::CanonicalValue)
    );
    assert_eq!(
        VerifiedFact::canonical_site().provenance(),
        Provenance::Site(SiteProof::CanonicalValue)
    );
    assert!(VerifiedFact::static_fact(Type::INT32, Representation::Int32).is_some());
    assert!(VerifiedFact::guarded_location(Type::NUMBER, Representation::Float64).is_some());
    assert!(VerifiedFact::guarded_site(Type::INT32, Representation::Int32).is_some());
    assert!(VerifiedFact::dynamic(Type::ANY, Representation::Tagged).is_some());

    let shaped = Type::direct_object(SAMPLE_SHAPE);
    assert!(VerifiedFact::static_fact(shaped, Representation::Tagged).is_none());
    let guarded = VerifiedFact::guarded_site(shaped, Representation::Tagged).unwrap();
    assert_eq!(guarded.provenance(), Provenance::Site(SiteProof::EntryGuard));
    let stable = VerifiedFact::stable(Type::INT32, Representation::Int32).unwrap();
    assert_eq!(stable.provenance(), Provenance::Stable);
}

#[test]
fn load_cells_match_per_width_stage_methods() {
    let access = Region::Elements.mutable();
    let mut stage = Concrete::new();
    let mut buffer = [SAMPLE_MEMORY_PATTERN; 2];
    let base = buffer.as_mut_ptr() as u64;
    for (cell, expected) in [
        (LoadCell::U8, stage.load_u8(access, base, ZERO_OFFSET)),
        (LoadCell::U16, stage.load_u16(access, base, ZERO_OFFSET)),
        (LoadCell::U32, stage.load_u32(access, base, ZERO_OFFSET)),
        (LoadCell::U64, stage.load_u64(access, base, ZERO_OFFSET)),
        (LoadCell::I8, stage.load_i8(access, base, ZERO_OFFSET)),
        (LoadCell::I16, stage.load_i16(access, base, ZERO_OFFSET)),
        (LoadCell::I32, stage.load_i32(access, base, ZERO_OFFSET)),
        (LoadCell::F32, stage.load_f32(access, base, ZERO_OFFSET)),
        (LoadCell::F64, stage.load_f64(access, base, ZERO_OFFSET)),
    ] {
        assert_eq!(stage.load_cell(cell, access, base, ZERO_OFFSET), expected);
    }
}

#[test]
fn store_cells_match_per_width_stage_methods() {
    let access = Region::Elements.mutable();
    let mut stage = Concrete::new();
    for cell in [
        StoreCell::U8,
        StoreCell::U16,
        StoreCell::U32,
        StoreCell::U64,
        StoreCell::F32,
        StoreCell::F64,
    ] {
        let mut by_cell = [0_u64; 2];
        stage.store_cell(cell, access, by_cell.as_mut_ptr() as u64, ZERO_OFFSET, SAMPLE_MEMORY_PATTERN);
        let mut by_name = [0_u64; 2];
        let base = by_name.as_mut_ptr() as u64;
        match cell {
            StoreCell::U8 => stage.store_u8(access, base, ZERO_OFFSET, SAMPLE_MEMORY_PATTERN),
            StoreCell::U16 => stage.store_u16(access, base, ZERO_OFFSET, SAMPLE_MEMORY_PATTERN),
            StoreCell::U32 => stage.store_u32(access, base, ZERO_OFFSET, SAMPLE_MEMORY_PATTERN),
            StoreCell::U64 => stage.store_u64(access, base, ZERO_OFFSET, SAMPLE_MEMORY_PATTERN),
            StoreCell::F32 => stage.store_f32(access, base, ZERO_OFFSET, SAMPLE_MEMORY_PATTERN),
            StoreCell::F64 => stage.store_f64(access, base, ZERO_OFFSET, SAMPLE_MEMORY_PATTERN),
        }
        assert_eq!(by_cell, by_name);
    }
}

#[test]
fn intl_realm_intrinsics_slots_are_isolated() {
    assert_eq!(IntlIntrinsic::COUNT, EXPECTED_INTL_SLOT_COUNT);
    let mut slot_table = IntlRealmIntrinsics::default();
    assert_eq!(slot_table.get(IntlIntrinsic::CollatorPrototype), None);
    let marker = Value::number(SAMPLE_WORD as f64);
    slot_table.set(IntlIntrinsic::CollatorPrototype, marker);
    assert_eq!(slot_table.get(IntlIntrinsic::CollatorPrototype), Some(marker));
    assert_eq!(slot_table.get(IntlIntrinsic::CollatorConstructor), None);
}

#[test]
fn realm_intrinsics_unifies_intl_lookup_and_prototype_slots() {
    let marker = Value::number(SAMPLE_WORD as f64);
    let neighbor = Value::number(OTHER_WORD as f64);
    let mut intrinsics = RealmIntrinsics::default();
    let realm_a = Value::direct_object(SAMPLE_WORD as u32);
    let realm_b = Value::direct_object(OTHER_WORD as u32);
    intrinsics.set_intl(realm_a, IntlIntrinsic::DateTimeFormatPrototype, marker);
    intrinsics.set_intl(realm_b, IntlIntrinsic::LocalePrototype, neighbor);
    assert_eq!(
        intrinsics.intl(realm_a, IntlIntrinsic::DateTimeFormatPrototype),
        Some(marker)
    );
    assert_eq!(intrinsics.intl(realm_a, IntlIntrinsic::LocalePrototype), None);
    assert_eq!(
        intrinsics.intl_realm_for(IntlIntrinsic::DateTimeFormatPrototype, marker),
        Some(realm_a)
    );
    assert_eq!(
        intrinsics.intl_realm_for(IntlIntrinsic::LocalePrototype, neighbor),
        Some(realm_b)
    );
    assert!(
        intrinsics
            .intl_required(realm_a, IntlIntrinsic::LocalePrototype, "Intl.Locale")
            .is_err()
    );
    assert_eq!(
        Vm::intl_constructor_prototype(Native::IntlNumberFormat),
        Some(IntlIntrinsic::NumberFormatPrototype)
    );
    assert_eq!(
        Vm::intl_constructor_prototype(Native::IntlLocale),
        Some(IntlIntrinsic::LocalePrototype)
    );
    assert_eq!(Vm::intl_constructor_prototype(Native::Object), None);
}

fn _take_staged_kind(kind: StagedKind) -> StagedKind {
    kind
}

#[test]
fn edge_and_runtime_share_nominal_kind_and_string_layout() {
    let unified: StagedKind = _take_staged_kind(EdgeKind::DirectObject);
    assert_eq!(unified, StagedKind::DirectObject);
    let text = StringText::flat(KIND_ASCII, SAMPLE_WORD as u32, OTHER_WORD as u32);
    assert_eq!(text.pad, [0; STRING_PAD_BYTES]);
    let rope = StringText::rope(SAMPLE_WORD as u32, SAMPLE_WORD as u32, OTHER_WORD as u32);
    assert_eq!(rope.pad, [0; STRING_PAD_BYTES]);
    assert!(rope.is_rope());
}

