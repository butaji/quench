use super::*;

/// The seeds at one core (`CompileWallShare` a whole compile), no invalidations, λ at its prior, μ at 1.
fn seeds() -> (CostTable, Prices) {
    let table = CALIBRATED.with_compile_wall_share(PER_MILLE);
    let prices = Prices {
        lambda: IrPerByte::measured(43 * PER_MILLE),
        mu_milli: PER_MILLE,
        p_permille: [0; DependencyClass::COUNT],
    };
    (table, prices)
}

fn runs(count: u64) -> Runs {
    Runs::measured(count)
}

#[test]
fn a_body_pays_its_entry_from_its_saving() {
    // Zero->Stencil per op: e_0 - e_1 = 40 - 20 = 20 Ir saved; compile + bytes = 48000 + 43 x 1024 = 92032 Ir.
    // n = 100: saving = 20 x 100 - 1320 = 680; R = 92032 x 100 / 680 = 13534.1, rounded up.
    let (table, prices) = seeds();
    let body = |ops| Unit::body(ops, DependencyClass::Shape);
    assert_eq!(threshold(&table, &prices, body(100), Depth::Zero, Depth::Stencil), runs(13535));
    // n = 66: 20 x 66 = 1320 is exactly the entry, so nothing is saved; n = 65 saves less than its entry.
    assert_eq!(threshold(&table, &prices, body(66), Depth::Zero, Depth::Stencil), Runs::MAX);
    assert_eq!(threshold(&table, &prices, body(65), Depth::Zero, Depth::Stencil), Runs::MAX);
}

#[test]
fn the_full_depth_threshold_is_the_formula_at_the_seeds() {
    // Stencil->Full per op: 20 - 12 = 8 Ir saved; compile + bytes = 64000 + 43 x 1024 = 108032 Ir.
    // n = 1000: saving = 8 x 1000 - 1320 = 6680; R = 108032 x 1000 / 6680 = 16172.5, rounded up.
    // Zero->Full per op: 40 - 12 = 28 Ir saved; n = 100: saving = 28 x 100 - 1320 = 1480; R = 108032 x 100 / 1480
    // = 7299.5, rounded up.
    let (table, prices) = seeds();
    let body = |ops| Unit::body(ops, DependencyClass::Shape);
    assert_eq!(threshold(&table, &prices, body(1000), Depth::Stencil, Depth::Full), runs(16173));
    assert_eq!(threshold(&table, &prices, body(100), Depth::Zero, Depth::Full), runs(7300));
    assert_eq!(threshold(&table, &prices, body(100), Depth::Full, Depth::Zero), Runs::ZERO);
}

#[test]
fn a_region_pays_its_entry_from_its_trips() {
    // Zero->Stencil, n = 10: one trip saves 20 x 10 = 200 < RegionEntry 560, so the region never pays; eight trips
    // save 20 x 10 x 8 - 560 = 1040 per entry: R = 92032 x 10 / 1040 = 884.9, rounded up.
    let (table, prices) = seeds();
    assert_eq!(threshold(&table, &prices, Unit::region(10, runs(1)), Depth::Zero, Depth::Stencil), Runs::MAX);
    assert_eq!(threshold(&table, &prices, Unit::region(10, runs(8)), Depth::Zero, Depth::Stencil), runs(885));
}

#[test]
fn the_seeds_skip_the_stencil_when_the_full_depth_is_allowed() {
    // 2 x 13535 >= 7300: a body with 7300 entries goes straight to full facts (n = 100).
    let (table, prices) = seeds();
    let unit = Unit::body(100, DependencyClass::Shape);
    let gate = Gate::of(&table, &prices, unit);
    let next = |count, cap| gate.next(Depth::Zero, runs(count), cap);
    assert_eq!(next(7299, DepthCap(Depth::Full)), Depth::Zero);
    assert_eq!(next(7300, DepthCap(Depth::Full)), Depth::Full);
}

#[test]
fn a_cap_below_full_keeps_the_stencil_step() {
    let (table, prices) = seeds();
    let unit = Unit::body(100, DependencyClass::Shape);
    let gate = Gate::of(&table, &prices, unit);
    let next = |count| gate.next(Depth::Zero, runs(count), DepthCap::B_JIT);
    assert_eq!(next(13534), Depth::Zero);
    assert_eq!(next(13535), Depth::Stencil);
}

#[test]
fn a_stencil_moves_to_full_at_its_own_threshold() {
    let (table, prices) = seeds();
    let unit = Unit::body(1000, DependencyClass::Shape);
    let gate = Gate::of(&table, &prices, unit);
    let next = |count| gate.next(Depth::Stencil, runs(count), DepthCap::DEFAULT);
    assert_eq!(next(16172), Depth::Stencil);
    assert_eq!(next(16173), Depth::Full);
}

#[test]
fn invalidations_of_a_class_raise_its_threshold() {
    // p = 1 on Feedback: (1+1) x 48000 + 43 x 1024 = 140032 Ir per op; R = 140032 x 100 / 680 = 20592.9, rounded up.
    // A Shape unit keeps p = 0 and its 13535.
    let (table, prices) = seeds();
    let feedback = Prices { p_permille: [PER_MILLE, 0, 0], ..prices };
    let unit = Unit::body(100, DependencyClass::Feedback);
    assert_eq!(threshold(&table, &prices, unit, Depth::Zero, Depth::Stencil), runs(13535));
    assert_eq!(threshold(&table, &feedback, unit, Depth::Zero, Depth::Stencil), runs(20593));
    let shaped = Unit::body(100, DependencyClass::Shape);
    assert_eq!(threshold(&table, &feedback, shaped, Depth::Zero, Depth::Stencil), runs(13535));
}

#[test]
fn a_startup_multiplier_delays_the_promotion() {
    // mu = 2: the cost doubles, 2 x 92032 x 100 / 680 = 27068.2, rounded up.
    let (table, prices) = seeds();
    let unit = Unit::body(100, DependencyClass::Shape);
    let startup = Prices { mu_milli: 2 * PER_MILLE, ..prices };
    assert_eq!(threshold(&table, &startup, unit, Depth::Zero, Depth::Stencil), runs(27069));
}

#[test]
fn more_work_never_revokes_entry_repayment() {
    let (table, _) = seeds();
    let body = |ops| Unit::body(ops, DependencyClass::Shape);
    let saving = |ops| entry_saving(&table, body(ops), Depth::Zero, Depth::Stencil);
    assert_eq!(saving(66), None);
    assert_eq!(saving(67), Some(Ir(20)));
    let boundary = u64::MAX / 20;
    assert_eq!(saving(boundary + 1), Some(Ir(boundary * 20 - 1300)));
    assert_eq!(saving(u64::MAX), Some(Ir(u64::MAX)));
    let mut unit = body(u64::MAX);
    unit.trips = Runs::MAX;
    assert_eq!(entry_saving(&table, unit, Depth::Zero, Depth::Full), Some(Ir(u64::MAX)));
    assert_eq!(entry_saving(&table, unit, Depth::Full, Depth::Zero), None);
}

#[test]
fn first_move_and_next_agree_even_at_saturation() {
    let depths = [Depth::Zero, Depth::Stencil, Depth::Full, Depth::Closed];
    let caps = [DepthCap::NO_JIT, DepthCap::B_JIT, DepthCap::U_JIT, DepthCap::COMPILE];
    let counts = [Runs::ZERO, Runs::ONE, runs(2), runs(3), runs(u64::MAX / 2 + 1), Runs::MAX];
    for zero_to_stencil in counts {
        for zero_to_full in counts {
            let gate = Gate { zero_to_stencil, zero_to_full, stencil_to_full: runs(2) };
            for at in depths {
                for cap in caps {
                    for n in counts {
                        let target = gate.next(at, n, cap);
                        assert_eq!(gate.promotion(at, n, cap), (target > at).then_some(target));
                    }
                    let first = counts.into_iter().find(|&n| gate.next(at, n, cap) != at);
                    assert_eq!(gate.first_move(at, cap), first.unwrap_or(Runs::MAX));
                    let forced = gate.next(at, Runs::MAX, cap);
                    assert_eq!(forced, at.max(cap.0.min(Depth::Full)));
                }
            }
        }
    }
}

#[test]
fn entry_cost_is_subtracted_before_narrowing() {
    let once = Runs::ONE;
    assert_eq!(Ir::MAX.net_over(1, Ir::ZERO, once, Ir::MAX), None);
    assert_eq!(Ir::MAX.net_over(2, Ir::ZERO, once, Ir::MAX), Some(Ir::MAX));
    assert_eq!(Ir::MAX.net_over(1, Ir::ZERO, runs(2), Ir::MAX), Some(Ir::MAX));
    assert_eq!(Ir::MAX.net_over(u64::MAX, Ir::ZERO, Runs::MAX, Ir::MAX), Some(Ir::MAX));
    assert_eq!(Ir::MAX.net_over(u64::MAX, Ir::ZERO, Runs::ZERO, Ir::ZERO), None);
}

#[test]
fn repeated_probes_can_use_up_the_savings_of_a_body_or_region() {
    let table = &CALIBRATED;
    for unit in [Unit::body(72, DependencyClass::Shape), Unit::region(17, runs(2))] {
        let pays = |probes| repays_with_probes(table, unit, Depth::Zero, Depth::Stencil, runs(probes));
        // Each unit saves 120 Ir before probes. Five probes consume the entire saving.
        assert_eq!(pays(0), repays_entry(table, unit, Depth::Zero, Depth::Stencil));
        assert!(pays(4));
        assert!(!pays(5));
        assert!(!pays(6));
    }
}

#[test]
fn a_linked_guest_boundary_is_priced_once_per_interpreted_trip() {
    let mut unit = Unit::region(10, runs(20));
    let saving = |unit, from, to| entry_saving(&CALIBRATED, unit, from, to);
    let flat = saving(unit, Depth::Zero, Depth::Stencil).unwrap();
    let deeper = saving(unit, Depth::Stencil, Depth::Full);
    unit.linked_call = true;
    let extra = CALIBRATED.ir(CostKind::CallGuest);
    assert_eq!(saving(unit, Depth::Zero, Depth::Stencil), Some(flat + extra * runs(20)));
    assert_eq!(saving(unit, Depth::Stencil, Depth::Full), deeper);
}

#[test]
fn repays_window_accounts_for_early_exits() {
    let table = &CALIBRATED;
    let unit = Unit::region(17, runs(2));
    assert_eq!(
        repays_window(table, unit, Depth::Zero, Depth::Stencil, (Runs::ONE, runs(2)), 4, Runs::ZERO),
        repays_with_probes(table, unit, Depth::Zero, Depth::Stencil, runs(4 * 2)),
    );
    assert!(!repays_window(
        table,
        unit,
        Depth::Zero,
        Depth::Stencil,
        (Runs::ONE, runs(2)),
        0,
        Runs::ONE,
    ));
}
