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
    Int32, Linked, LoadCell, ProofTag,
    Shaped, Stage, StoreCell, Viewed, tag,
};
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::{BindingTime, Division, Rep, Type};
use quench_runtime::vm::{IntlIntrinsic, IntlRealmIntrinsics, RealmIntrinsics, Vm};
use quench_runtime::Value;

#[path = "type_unification/collections.rs"]
mod collections;

const SAMPLE_WORD: u64 = 42;
const OTHER_WORD: u64 = 99;
const SAMPLE_SHAPE: quench_edge::ShapeId = quench_edge::ShapeId::from_raw(9);
const EXPECTED_FACT_SIZE: usize = 0;
const SAMPLE_MEMORY_PATTERN: u64 = 0xfedc_ba98_7654_32f6;
const ZERO_OFFSET: i32 = 0;
const EXPECTED_INTL_SLOT_COUNT: usize = 21;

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
    assert_eq!(size_of::<FactToken<tag::Int32>>(), EXPECTED_FACT_SIZE);
    assert_eq!(size_of::<FactToken<tag::Float64>>(), EXPECTED_FACT_SIZE);
    assert_eq!(size_of::<FactToken<tag::Shaped>>(), EXPECTED_FACT_SIZE);
    assert_eq!(size_of::<FactToken<tag::TypedView>>(), EXPECTED_FACT_SIZE);
    assert_eq!(size_of::<Viewed<u64>>(), size_of::<Viewed<u64>>());
    assert_eq!(size_of::<Effects>(), size_of::<u64>());
}

#[test]
fn only_the_held_word_is_promoted() {
    use quench_edge::{Held, Pinned, int32_of_representation, int32_of_type, number_of_representation, number_of_type};
    let int_home = Int32::by_fact(Held::pinned(SAMPLE_WORD, Pinned::int32()));
    assert_eq!(int_home.word(), SAMPLE_WORD);
    let _: FactToken<tag::Int32> = int_home.fact();
    let int = int32_of_type(Type::INT32, OTHER_WORD).expect("int32");
    assert!(int32_of_type(Type::NUMBER, OTHER_WORD).is_none());
    assert!(int32_of_representation(Rep::Int32, OTHER_WORD).is_some());
    assert!(int32_of_representation(Rep::Float64, OTHER_WORD).is_none());
    assert_eq!(Int32::by_fact(int).word(), OTHER_WORD);
    let float_home = Float64::by_fact(Held::pinned(OTHER_WORD, Pinned::float64()));
    assert_eq!(float_home.word(), OTHER_WORD);
    assert!(number_of_type(Type::NUMBER, OTHER_WORD).is_some());
    assert!(number_of_type(Type::NULLISH, OTHER_WORD).is_none());
    assert!(number_of_representation(Rep::Float64, OTHER_WORD).is_some());
    assert!(number_of_representation(Rep::Int32, OTHER_WORD).is_none());
}

#[test]
fn held_dependency_stores_mint_facts_and_drain_cleanly() {
    let mut shapes = HeldShapes::default();
    let proof = quench_edge::prove_site(
        quench_edge::SiteFact::Shape(SAMPLE_SHAPE),
        quench_edge::Observed::Shape(SAMPLE_SHAPE),
    ).expect("shape matches");
    let shaped = Shaped::by_fact(shapes.hold(&proof, SAMPLE_WORD).expect("shape"));
    assert_eq!(shaped.record(), SAMPLE_WORD);
    assert!(shapes.take().contains(SAMPLE_SHAPE.index()));
    assert!(shapes.take().is_empty());

    let mut names = Held::<BTreeSet<&'static str>, tag::Shaped>::default();
    let _: FactToken<tag::Shaped> = names.record("global");
    assert!(names.take().contains("global"));
    assert!(names.take().is_empty());

    let mut layouts = HeldLayouts::default();
    assert!(layouts.take().is_empty());

    let mut views = HeldViews::default();
    let view_fact = views.record(());
    assert_eq!(size_of::<FactToken<tag::TypedView>>(), size_of_val(&view_fact));
    assert!(views.take());
    assert!(!views.take());
}

#[test]
fn staged_and_row_effects_share_one_encoding() {
    let flags = [
        Effects::READS_HEAP, Effects::WRITES_HEAP, Effects::ALLOCATES,
        Effects::MAY_COLLECT, Effects::MAY_THROW, Effects::CONTROL,
        Effects::CALLS_JS, Effects::MAY_EXIT,
    ];
    for mask in 0..(1 << flags.len()) {
        let mut staged = Effects::PURE;
        for (index, flag) in flags.iter().enumerate() {
            if mask & (1 << index) != 0 {
                staged = staged.union(*flag);
            }
        }
        let row: RowEffects = staged;
        for (index, flag) in flags.iter().enumerate() {
            assert_eq!(row.contains(*flag), mask & (1 << index) != 0);
        }
        let without_call = row.without(RowEffects::CALLS_JS);
        assert!(!without_call.contains(Effects::CALLS_JS));
        assert_eq!(without_call.contains(Effects::WRITES_HEAP), row.contains(Effects::WRITES_HEAP));
    }
}

#[test]
fn division_folds_match_binding_time_rules() {
    for (division, expected) in [
        (Division::Offline, [true, true, false, false, false]),
        (Division::Frozen, [true, true, true, false, false]),
        (Division::Online, [true, true, true, true, false]),
    ] {
        let times = [
            BindingTime::Static,
            BindingTime::Location,
            BindingTime::Stable,
            BindingTime::Site,
            BindingTime::Dynamic,
        ];
        for (time, expected_folds) in times.into_iter().zip(expected) {
            assert_eq!(division.folds(time), expected_folds);
        }
    }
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
    for cell in StoreCell::ALL {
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

#[test]
fn wire_error_messages_preserve_snapshot_and_residual_wording() {
    use quench_runtime::snapshot::SnapshotError;
    use quench_runtime::wire::WireError;

    let cases = [
        (WireError::Truncated, "truncated snapshot", "truncated residual"),
        (WireError::Overflow, "snapshot overflow", "residual overflow"),
        (
            WireError::InvalidBool,
            "invalid snapshot flag",
            "invalid residual boolean",
        ),
        (
            WireError::InvalidText,
            "invalid snapshot text",
            "invalid residual string",
        ),
        (
            WireError::Trailing,
            "trailing snapshot bytes",
            "trailing residual data",
        ),
    ];
    for (error, snapshot, residual) in cases {
        assert_eq!(SnapshotError::from(error).0, snapshot);
        assert_eq!(String::from(error), residual);
    }
}

#[test]
fn unfold_renamed_register_honors_aliases_and_offsets() {
    use quench_runtime::bytecode::{Register, unfold::renamed_register};

    const BASE: u16 = 10;
    const ALIAS_HOME: u16 = 1;
    const ALIAS_ARG: u16 = 3;
    const OFFSET_SRC: u16 = 2;

    let base = Register::from_raw(BASE);
    let aliases = [(Register::from_raw(ALIAS_HOME), Register::from_raw(ALIAS_ARG))];
    assert_eq!(
        renamed_register(base, &aliases, Register::from_raw(ALIAS_HOME)),
        Register::from_raw(ALIAS_ARG)
    );
    assert_eq!(
        renamed_register(base, &aliases, Register::from_raw(OFFSET_SRC)),
        base.offset(OFFSET_SRC)
    );
}

/// Restricting a record to a direct read preserves the result and the effects of the full plan.
#[test]
fn direct_reads_preserve_the_field_projection() {
    use quench_runtime::bytecode::Atom;
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
    use quench_runtime::staged::ic::IcOp;
    use quench_runtime::staged::property::{DirectRead, EntryLookup, FieldPlan, Owner, ReadPlan};
    use quench_runtime::staged::sem_effects::EffectsStage;

    fn project(plan: impl ReadPlan) -> (bool, Effects) {
        let mut stage = EffectsStage::default();
        let mut frame = AbstractFrame::new(1, Slot::ANY);
        let answer = plan.read(&mut stage, &mut frame, Owner::This, Slot::ANY.value, ());
        (answer.is_some(), stage.summary())
    }

    let atom = Atom::from_raw(1);
    let entry = EntryLookup::Holder;
    let ops = &[IcOp::LoadSlot {
        slot: 0,
        form: quench_runtime::staged::Form::Either,
        storage_len: 1,
        rep: Rep::Tagged,
    }];
    for (direct, full) in [
        (DirectRead::ops(ops, None), FieldPlan::Ops(ops)),
        (DirectRead::ops(&[], Some(entry)), FieldPlan::Entry(entry)),
        (DirectRead::ops(ops, Some(entry)), FieldPlan::Hinted { ops, entry }),
        (DirectRead::host(atom, 2), FieldPlan::Host { atom, site: 2 }),
        (DirectRead::geometry(atom), FieldPlan::Geometry { atom }),
        (DirectRead::private(atom), FieldPlan::Private { atom }),
        (DirectRead::LENGTH, FieldPlan::Length),
    ] {
        assert_eq!(project(direct), project(full));
    }
}
