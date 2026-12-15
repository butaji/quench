use super::*;
use quench_rows::cost::{CALIBRATED, DependencyClass, threshold};
use quench_rows::depth_state::BJit;

type Memo = MemoEntry<()>;

fn compare(cap: CapFor) {
    let prices = crate::vm::cost_facts::prices();
    for ops in [1, 30, 48, 67, 200, 1024] {
        let unit = Unit::body(ops, DependencyClass::Feedback);
        let mut counts = vec![Runs::ZERO, Runs::ONE, Runs::MAX];
        for to in [Depth::Stencil, Depth::Full] {
            let due = threshold(&CALIBRATED, &prices, unit, Depth::Zero, to);
            counts.extend([
                Runs::measured(due.get().saturating_sub(1)),
                due,
                due + Runs::ONE,
            ]);
        }
        for runs in counts {
            let memo = Memo::start()
                .decide(&CALIBRATED, &prices, unit, Runs::ZERO, cap)
                .started();
            let stays = memo.stays(&prices, unit, runs, cap.cap());
            let decision = memo.decide(&CALIBRATED, &prices, unit, runs, cap);
            assert_eq!(stays, matches!(decision, Decided::Settled(_)));
        }
    }
}

#[test]
fn borrowed_decisions_match_owning_decisions_at_thresholds() {
    compare(CapFor::NoJit(Capped::new()));
    compare(CapFor::BJit(Capped::new()));
    compare(CapFor::UJit(Capped::new()));
    compare(CapFor::Compile(Capped::new()));
}

#[test]
fn changes_reopen_a_settled_decision_without_losing_the_residual() {
    let prices = crate::vm::cost_facts::prices();
    let unit = Unit::body(1024, DependencyClass::Shape);
    let cap = Capped::<BJit>::new();
    let memo = Memo::start()
        .decide(&CALIBRATED, &prices, unit, Runs::MAX, CapFor::BJit(cap))
        .started();
    let memo = memo.install_stencil(cap).ok().unwrap();
    assert!(memo.stays(&prices, unit, Runs::MAX, cap.cap()));
    assert!(!memo.stays(&prices, unit, Runs::MAX, DepthCap::U_JIT));
    let mut changed = prices;
    changed.mu_milli += 1;
    assert!(!memo.stays(&changed, unit, Runs::ZERO, cap.cap()));
    let other = Unit::body(1, DependencyClass::Feedback);
    assert!(!memo.stays(&prices, other, Runs::ZERO, cap.cap()));
    let memo = memo
        .decide(&CALIBRATED, &prices, unit, Runs::MAX, CapFor::UJit(Capped::new()))
        .started();
    assert!(memo.stays(&prices, unit, Runs::MAX, cap.cap()));
    let (Depth::Stencil, zero) = memo.abandon().retire().ok().unwrap() else {
        panic!("abandon must restore the installed stencil");
    };
    assert!(!zero.stays(&prices, unit, Runs::MAX, cap.cap()));
    assert!(zero.refuse().stays(&prices, unit, Runs::MAX, cap.cap()));
}

#[test]
fn full_promotion_prices_the_depth_it_restores() {
    let prices = crate::vm::cost_facts::prices();
    let unit = Unit::body(1024, DependencyClass::Shape);
    let base = Capped::<BJit>::new();
    let stencil = Memo::start()
        .decide(&CALIBRATED, &prices, unit, Runs::MAX, CapFor::BJit(base))
        .started()
        .install_stencil(base).ok().unwrap();
    for (memo, from) in [(Memo::start(), Depth::Zero), (stencil, Depth::Stencil)] {
        let Decided::Compile(promotion) =
            memo.decide(&CALIBRATED, &prices, unit, Runs::MAX, CapFor::UJit(Capped::new()))
        else {
            panic!("expected full promotion");
        };
        assert_eq!(promotion.full_from(), Some(from));
        let restored = promotion.abandon::<()>();
        assert!(matches!((from, restored.state()),
            (Depth::Zero, DepthState::Zero(_)) | (Depth::Stencil, DepthState::Stencil(_))
        ));
    }
}
