use crate::reactive::{Dependent, Graph};
use crate::{
    Basis, DepId, Exact, Fact, Facts, Interval, Kind, Kinds, Lattice, Life, Place, ShapeId, Slot,
    Ty, representation,
};

fn laws<L: Lattice + std::fmt::Debug>(values: &[L]) {
    for a in values {
        assert_eq!(a.join(a), *a);
        assert_eq!(a.join(&L::bottom()), *a);
        assert_eq!(a.meet(&L::top()), *a);
        for b in values {
            assert_eq!(a.join(b), b.join(a));
            assert!(a.leq(&a.join(b)));
            assert!(a.meet(b).leq(a));
        }
    }
}

#[test]
fn every_domain_is_a_lattice() {
    laws(&[
        Kinds::of(Kind::Int),
        Kinds::of(Kind::Str),
        Kinds::ALL,
        Kinds::NONE,
    ]);
    laws(&[
        Interval::point(3),
        Interval::I32,
        Interval::EMPTY,
        Interval { lo: -5, hi: 9 },
    ]);
    laws(&[Exact::Is(1), Exact::Is(2), Exact::None, Exact::Any]);
    let places = [
        None,
        Some(Place::Register),
        Some(Place::Frame),
        Some(Place::Region),
        Some(Place::Static),
        Some(Place::Heap),
    ];
    laws::<Life>(&places);
    assert_eq!(
        Some(Place::Static).join(&Some(Place::Frame)),
        Some(Place::Heap)
    );
    laws(&[
        Ty::int(Interval::point(1)),
        Ty::object(ShapeId(4)),
        Ty::kind(Kind::Str),
        Ty::bottom(),
    ]);
}

#[test]
fn representation_follows_the_type() {
    assert_eq!(
        representation(&Ty::int(Interval { lo: 0, hi: 99 })),
        Exact::Is(Slot::I32)
    );
    let wide = Ty::int(Interval {
        lo: 0,
        hi: i64::from(i32::MAX) + 1,
    });
    assert_eq!(representation(&wide), Exact::Is(Slot::I64));
    let number = Ty::int(Interval::point(1)).join(&Ty::kind(Kind::Float));
    assert_eq!(representation(&number), Exact::Is(Slot::F64));
    assert_eq!(
        representation(&number.join(&Ty::kind(Kind::Str))),
        Exact::Is(Slot::Tagged)
    );
    assert_eq!(Kinds::of(Kind::Bool).single(), Some(Kind::Bool));
}

#[test]
fn a_join_keeps_the_weaker_basis_and_both_dependencies() {
    let proven = Fact::proven(Ty::int(Interval::point(1)), || true).unwrap();
    assert!(Fact::proven(Ty::kind(Kind::Str), || false).is_none());
    let observed = Fact::observed(Ty::int(Interval::point(2)), DepId(7));
    let joined = proven
        .join(&observed)
        .join(&Fact::observed(Ty::int(Interval::point(3)), DepId(1)));
    assert_eq!(*joined.value(), Ty::int(Interval { lo: 1, hi: 3 }));
    let deps: Vec<DepId> = joined.basis().deps().unwrap().iter().collect();
    assert_eq!(deps, [DepId(1), DepId(7)]);
    assert_eq!(
        Fact::declared(Ty::kind(Kind::Str)).join(&proven).basis(),
        &Basis::Declared
    );
    assert_eq!(Facts::of(proven).repr, Exact::Is(Slot::I32));
}

#[test]
fn a_changed_dependency_retires_its_dependents_once() {
    let mut graph = Graph::default();
    let fact = Fact::observed(Ty::object(ShapeId(1)), DepId(3))
        .join(&Fact::observed(Ty::bottom(), DepId(0)));
    let deps = fact.basis().deps().unwrap();
    graph.subscribe(deps, Dependent(9));
    graph.subscribe(deps, Dependent(9));
    graph.subscribe(&crate::Deps::of(DepId(3)), Dependent(2));
    assert_eq!(graph.change(DepId(3)), [Dependent(2), Dependent(9)]);
    assert!(graph.change(DepId(3)).is_empty());
    assert_eq!(graph.change(DepId(0)), [Dependent(9), Dependent(9)][..1]);
}
