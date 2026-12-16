use crate::reactive::{Dependent, Graph};
use crate::{
    Basis, DepId, Engine, Exact, Facts, Head, Interval, Kind, Kinds, Lattice, Lifetime, Regions,
    Repr, ShapeId, Signature, Terms, Ty, representation,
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
    laws(&[
        Ty::int(Interval::point(1)),
        Ty::object(ShapeId(4)),
        Ty::kind(Kind::Str),
        Ty::bottom(),
    ]);
}

#[test]
fn a_changed_dependency_retires_its_dependents_once() {
    let mut graph = Graph::default();
    let fact = Facts::observed(Ty::object(ShapeId(1)), DepId(3)).join(
        &Facts::observed(Ty::bottom(), DepId(0)),
        &Regions::default(),
    );
    let deps = fact.basis().deps().unwrap();
    graph.subscribe(deps, Dependent(9));
    graph.subscribe(deps, Dependent(9));
    graph.subscribe(&crate::Deps::of(DepId(3)), Dependent(2));
    assert_eq!(graph.change(DepId(3)), [Dependent(2), Dependent(9)]);
    assert!(graph.change(DepId(3)).is_empty());
    assert_eq!(graph.change(DepId(0)), [Dependent(9), Dependent(9)][..1]);
}

#[test]
fn facts_join_weaken_the_basis_and_entail_by_precision() {
    let regions = Regions::default();
    let proven = Facts::proven(Ty::int(Interval::point(1)), || true).unwrap();
    assert!(Facts::proven(Ty::kind(Kind::Str), || false).is_none());
    let observed = Facts::observed(Ty::int(Interval::point(3)), DepId(7));
    let joined = proven.join(&observed, &regions);
    assert_eq!(*joined.ty(), Ty::int(Interval { lo: 1, hi: 3 }));
    assert_eq!(joined.repr(), Repr::I32);
    assert_eq!(
        joined.basis().deps().unwrap().iter().collect::<Vec<_>>(),
        [DepId(7)]
    );
    assert_eq!(
        Facts::declared(Ty::kind(Kind::Str))
            .join(&proven, &regions)
            .basis(),
        &Basis::Declared
    );
    assert!(proven.entails(&Facts::any(), &regions));
    assert!(!Facts::any().entails(&proven, &regions));
    assert!(
        proven
            .clone()
            .living(Lifetime::Register)
            .entails(&proven, &regions)
    );
    let number = Ty::int(Interval::point(1)).join(&Ty::kind(Kind::Float));
    assert_eq!(representation(&number), Repr::F64);
    assert_eq!(
        representation(&number.join(&Ty::kind(Kind::Str))),
        Repr::Any
    );
}

/// `(add (lit a) (lit b))` folds to a literal when both holes are proven ints; the rule's guard
/// is the holes' signatures.
fn add_rule(terms: &mut Terms, add: Head) -> crate::TermId {
    let int = Facts::constant(Ty::int(Interval::I32));
    let (a, b) = (terms.hole(0, int.clone()), terms.hole(1, int));
    let pattern = terms.node(add, 0, &[a, b]);
    let folded = terms.head("folded");
    let replacement = terms.node(folded, 0, &[a, b]);
    terms.node(Head::RULE, 0, &[pattern, replacement])
}

#[test]
fn terms_are_hash_consed_and_rules_rewrite_under_their_guard() {
    let mut terms = Terms::default();
    let add = terms.head("add");
    assert_eq!(terms.head("add"), add);
    assert_eq!(terms.name(Head::SEQ), "seq");
    let small = terms.sign(Signature::value(Facts::constant(Ty::int(Interval::point(
        2,
    )))));
    let two = terms.make(Head::LIT, 2, small, &[]);
    let unknown = terms.node(Head::VAR, 0, &[]);
    let typed = terms.node(add, 0, &[two, two]);
    assert_eq!(terms.node(add, 0, &[two, two]), typed);
    let mut other = Terms::default();
    let (later, sum) = (other.head("later"), other.head("add"));
    assert_ne!((later, sum).1, add);
    let small_again = other.sign(Signature::value(Facts::constant(Ty::int(Interval::point(
        2,
    )))));
    let two_again = other.make(Head::LIT, 2, small_again, &[]);
    let same = other.node(sum, 0, &[two_again, two_again]);
    assert_eq!(other.digest(same), terms.digest(typed));
    let untyped = terms.node(add, 0, &[two, unknown]);
    let rule = add_rule(&mut terms, add);
    let mut engine = Engine::new(terms, Regions::default());
    engine.enable(rule);
    let (typed_site, untyped_site) = (engine.site(typed, None), engine.site(untyped, None));
    let folded = engine.demand(typed_site);
    assert_eq!(engine.terms.name(engine.terms.head_of(folded)), "folded");
    assert_eq!(engine.demand(untyped_site), untyped);
}

#[test]
fn a_changed_dependency_retires_the_smallest_site() {
    let mut terms = Terms::default();
    let add = terms.head("add");
    let seen = terms.sign(Signature::value(Facts::observed(
        Ty::int(Interval::point(5)),
        DepId(9),
    )));
    let five = terms.make(Head::LIT, 5, seen, &[]);
    let inner = terms.node(add, 0, &[five, five]);
    let outer = terms.node(Head::SEQ, 0, &[inner]);
    let rule = add_rule(&mut terms, add);
    let mut engine = Engine::new(terms, Regions::default());
    engine.enable(rule);
    let parent = engine.site(outer, None);
    let child = engine.site(inner, Some(parent));
    assert_ne!(engine.demand(child), inner);
    assert_eq!(engine.retire(DepId(9)), [child]);
    assert_eq!(engine.resolve(child), inner);
    assert_eq!(engine.resolve(parent), outer);
    assert!(engine.retire(DepId(9)).is_empty());
}

#[test]
fn the_budget_bounds_rewriting_and_variants() {
    let mut terms = Terms::default();
    let spin = terms.head("spin");
    let hole = terms.hole(0, Facts::any());
    let pattern = terms.node(spin, 0, &[hole]);
    let wrapped = terms.node(spin, 0, &[pattern]);
    let rule = terms.node(Head::RULE, 0, &[pattern, wrapped]);
    let unknown = terms.node(Head::VAR, 0, &[]);
    let start = terms.node(spin, 0, &[unknown]);
    let mut engine = Engine::new(terms, Regions::default());
    engine.enable(rule);
    engine.budget.steps = 5;
    engine.budget.variants = 1;
    let site = engine.site(start, None);
    assert_eq!(engine.site(start, None), site);
    let residual = engine.demand(site);
    assert!(engine.terms.size(residual) <= 8);
}
