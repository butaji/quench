//! The laws of the row algebra as typed tests: the functor laws of a projection, the category laws of `seq`, and the
//! laws of ordered traces (`then` is associative with `pure` as identity; order is kept; commuting is decided).

use crate::algebra::{Algebra, CostOf, TraceOf, map};
use crate::effects::{CallSig, Control, EffectSet, Pure, Reads, Writes};
use crate::epoch::{Next, Start};
use crate::region::FunctionId;
use crate::reorder::swap;
use crate::row::RowRef;
use crate::testing::{Table, leaf, project};
use crate::trace::{Step, Trace};
use crate::typed::Term;
use crate::{Combinator, Effects, Ir, Lattice, Test, Trip};
use crate::lattice::assert_laws;

fn samples() -> Vec<Combinator> {
    vec![
        Combinator::id(),
        leaf(1),
        leaf(3),
        leaf(4),
        Combinator::guard(9, leaf(4)),
        Combinator::kernel(0, 10, leaf(3)),
        Combinator::branch(Test::Pure, leaf(1), leaf(3)),
        Combinator::loop_(Trip::Fixed(3), leaf(4)),
        Combinator::call(FunctionId::from_raw(1)),
        Combinator::seq(leaf(4), leaf(3)),
    ]
}

#[test]
fn projection_is_a_functor_over_seq() {
    for a in samples() {
        for b in samples() {
            let fused = project(&Combinator::seq(a.clone(), b.clone()));
            assert_eq!(fused, Combinator::seq(project(&a), project(&b)));
        }
    }
}

#[test]
fn projection_preserves_the_identity() {
    assert_eq!(project(&Combinator::id()), Combinator::id());
}

/// A tier is a functor: its image of the unit is the unit, and its image of a `seq` is the `seq` of the images. The
/// second law is what `Combinator::seq`'s normal forms (fused runs, reassociation) must not change.
fn functor_laws<A: Algebra>(make: impl Fn() -> A)
where
    A::Code: PartialEq + core::fmt::Debug,
{
    for a in samples() {
        let mut algebra = make();
        let image = map(&mut algebra, &a);
        assert_eq!(map(&mut algebra, &Combinator::seq(Combinator::id(), a.clone())), image);
        assert_eq!(map(&mut algebra, &Combinator::seq(a.clone(), Combinator::id())), image);
        for b in samples() {
            let fused = map(&mut algebra, &Combinator::seq(a.clone(), b.clone()));
            let (first, then) = (map(&mut algebra, &a), map(&mut algebra, &b));
            assert_eq!(fused, algebra.seq(first, then));
        }
    }
    assert_eq!(map(&mut make(), &Combinator::id()), make().id());
}

#[test]
fn cost_is_a_functor_additive_along_seq() {
    functor_laws(|| CostOf(&Table));
}

#[test]
fn trace_is_a_functor_concatenating_along_seq() {
    functor_laws(|| TraceOf(&Table));
}

/// A concrete run: a term maps a machine word to a word. Each row mixes its opcode in, a loop repeats its body, and a
/// call mixes its callee in. Its laws are observational: `seq` is the composition of the runs.
struct Run;

impl Algebra for Run {
    type Code = Box<dyn Fn(u64) -> u64>;
    fn row(&mut self, row: RowRef) -> Self::Code {
        let op = u64::from(row.op);
        Box::new(move |word| word.wrapping_mul(31).wrapping_add(op))
    }
    fn id(&mut self) -> Self::Code {
        Box::new(|word| word)
    }
    fn seq(&mut self, first: Self::Code, then: Self::Code) -> Self::Code {
        Box::new(move |word| then(first(word)))
    }
    fn leave(&mut self) -> Self::Code {
        Box::new(|word| word)
    }
    /// The run takes the taken arm: its tests are assumed to hold, as a quickened form's facts are.
    fn branch(&mut self, _test: Test, taken: Self::Code, _other: Self::Code) -> Self::Code {
        taken
    }
    fn loop_(&mut self, trip: Trip, body: Self::Code) -> Self::Code {
        Box::new(move |word| (0..trip.estimate()).fold(word, |word, _| body(word)))
    }
    fn call(&mut self, function: FunctionId) -> Self::Code {
        let callee = function.raw() as u64;
        Box::new(move |word| word ^ callee)
    }
}

#[test]
fn a_concrete_run_is_a_functor_on_sample_inputs() {
    for a in samples() {
        for b in samples() {
            let fused = map(&mut Run, &Combinator::seq(a.clone(), b.clone()));
            let (first, then) = (map(&mut Run, &a), map(&mut Run, &b));
            for word in [0, 1, 7, u64::MAX] {
                assert_eq!(fused(word), then(first(word)), "{a:?} then {b:?} at {word}");
            }
        }
    }
}

#[test]
fn seq_is_associative_and_id_is_its_unit() {
    for a in samples() {
        assert_eq!(Combinator::seq(Combinator::id(), a.clone()), a);
        assert_eq!(Combinator::seq(a.clone(), Combinator::id()), a);
        for b in samples() {
            for c in samples() {
                let left = Combinator::seq(Combinator::seq(a.clone(), b.clone()), c.clone());
                let right = Combinator::seq(a.clone(), Combinator::seq(b.clone(), c.clone()));
                assert_eq!(left, right);
            }
        }
    }
}

#[test]
fn trace_then_is_associative_with_pure_as_identity() {
    for a in samples() {
        let (ta, tb, tc) = (a.trace(&Table), leaf(4).trace(&Table), leaf(3).trace(&Table));
        let left = ta.clone().then(tb.clone()).then(tc.clone());
        let right = ta.clone().then(tb.clone().then(tc.clone()));
        assert_eq!(left, right);
        assert_eq!(Trace::pure().then(ta.clone()), ta);
        assert_eq!(ta.clone().then(Trace::pure()), ta);
    }
}

#[test]
fn a_seq_traces_to_the_concatenation_of_its_parts() {
    for a in samples() {
        for b in samples() {
            let joined = Combinator::seq(a.clone(), b.clone()).trace(&Table);
            assert_eq!(joined, a.trace(&Table).then(b.trace(&Table)));
        }
    }
}

#[test]
fn order_is_kept_write_then_read_is_not_read_then_write() {
    let write_read = Combinator::seq(leaf(3), leaf(4)).trace(&Table);
    let read_write = Combinator::seq(leaf(4), leaf(3)).trace(&Table);
    assert_ne!(write_read, read_write);
    assert_eq!(write_read.steps(), &[Step::Atom(Effects::WRITES_HEAP), Step::Atom(Effects::READS_HEAP)]);
    // The union forgets the order, which is why it is only a summary.
    assert_eq!(write_read.summary(), read_write.summary());
}

#[test]
fn a_write_and_a_read_never_commute_in_either_order() {
    let (write, read) = (leaf(3).trace(&Table), leaf(4).trace(&Table));
    assert!(!write.commutes_with(&read));
    assert!(!read.commutes_with(&write));
    assert!(!write.commutes_with(&write));
}

#[test]
fn reads_commute_and_the_pure_trace_commutes_with_anything() {
    let read = leaf(4).trace(&Table);
    assert!(read.commutes_with(&read));
    assert!(Trace::pure().commutes_with(&leaf(3).trace(&Table)));
    assert!(leaf(1).trace(&Table).commutes_with(&leaf(3).trace(&Table)));
}

#[test]
fn allocation_throw_control_and_exit_never_commute() {
    let pure = Trace::pure();
    for never in [Effects::ALLOCATES, Effects::MAY_THROW, Effects::CONTROL, Effects::MAY_EXIT] {
        assert!(!Trace::of(Step::Atom(never)).commutes_with(&pure));
        assert!(!Trace::of(Step::Atom(never)).commutes_with(&Trace::of(Step::Atom(never))));
    }
    assert!(!Combinator::guard(9, leaf(1)).trace(&Table).commutes_with(&leaf(1).trace(&Table)));
}

#[test]
fn a_kernel_is_one_loop_step_and_a_call_one_opaque_step() {
    let body = Combinator::seq(leaf(3), leaf(4));
    let kernel = Combinator::kernel(0, 10, body).trace(&Table);
    let loop_effects = Effects::WRITES_HEAP.join(Effects::READS_HEAP).join(Effects::CONTROL);
    assert_eq!(kernel.steps(), &[Step::Loop(loop_effects)]);
    let call = Combinator::call(FunctionId::from_raw(1)).trace(&Table);
    assert!(matches!(call.steps(), [Step::Opaque(_)]));
}

/// The effects `seq`, `branch` and `loop_` join from their parts: the union, with control for a choice or a loop.
#[test]
fn a_composites_effects_are_the_join_of_its_parts() {
    for a in samples() {
        for b in samples() {
            let whole = Combinator::seq(a.clone(), b.clone());
            assert_eq!(whole.effects(&Table), a.effects(&Table).union(b.effects(&Table)));
        }
    }
    let (test, taken, otherwise) = (leaf(1), leaf(3), leaf(4));
    let branch = Combinator::branch(test.clone(), taken.clone(), otherwise.clone());
    let join = Effects::WRITES_HEAP.union(Effects::READS_HEAP).union(Effects::CONTROL);
    assert_eq!(branch.trace(&Table).steps(), &[Step::Atom(Effects::PURE), Step::Branch(join)]);
    assert_eq!(branch.effects(&Table), test.effects(&Table).union(join));
}

/// A branch costs its test then its dearer arm: the arms are alternatives, so only one of them runs.
#[test]
fn a_branch_costs_its_test_and_its_dearer_arm() {
    let branch = Combinator::branch(leaf(1), leaf(3), leaf(4));
    assert_eq!(branch.cost(&Table), Cost::ir(1 + 4));
    let mut rows = Vec::new();
    branch.rows(&mut rows);
    assert_eq!(rows.len(), 3);
}

#[test]
fn a_guard_exit_comes_before_its_row() {
    let guarded = Combinator::guard(9, leaf(3)).trace(&Table);
    assert_eq!(guarded.steps(), &[Step::Atom(Effects::MAY_EXIT), Step::Atom(Effects::WRITES_HEAP)]);
}

#[test]
fn a_pure_branch_of_equal_arms_is_its_arm() {
    assert_eq!(Combinator::branch(Test::Pure, leaf(4), leaf(4)), leaf(4));
    assert_ne!(Combinator::branch(Test::Pure, leaf(1), leaf(3)), leaf(1));
}

#[test]
fn a_guard_is_a_branch_whose_other_arm_leaves() {
    assert_eq!(Combinator::guard(9, leaf(3)), Combinator::branch(Test::Fact(9), leaf(3), Combinator::Leave));
    let pure = Combinator::branch(Test::Pure, leaf(1), leaf(3));
    assert_eq!(pure.cost(&Table), Ir::measured(3));
    assert_eq!(pure.effects(&Table), Effects::WRITES_HEAP);
    assert_eq!(pure.trace(&Table).steps(), &[Step::Branch(Effects::WRITES_HEAP)]);
}

#[test]
fn a_fixed_loop_is_its_body_in_sequence() {
    let body = Combinator::seq(leaf(3), leaf(4));
    let unrolled = (0..3).fold(Combinator::id(), |tail, _| Combinator::seq(body.clone(), tail));
    let looped = Combinator::loop_(Trip::Fixed(3), body);
    for word in [0, 1, 7, u64::MAX] {
        assert_eq!(map(&mut Run, &looped)(word), map(&mut Run, &unrolled)(word));
    }
    assert_eq!(looped.cost(&Table), unrolled.cost(&Table));
    assert_eq!(looped.effects(&Table), unrolled.effects(&Table).join(Effects::CONTROL));
}

#[test]
fn a_term_admitted_at_its_signature_and_epoch_only() {
    assert!(Term::<Pure>::leaf(RowRef::new(4, 0), &Table).is_none());
    assert!(Term::<Reads>::leaf(RowRef::new(3, 0), &Table).is_none(), "a store moves the epoch");
    assert!(Term::<Writes, Start, Next<Start>>::moving_leaf(RowRef::new(4, 0), &Table).is_none());
    let read = Term::<Reads>::leaf(RowRef::new(4, 0), &Table).expect("a read is within Reads");
    let write = Term::<Writes, Start, Next<Start>>::moving_leaf(RowRef::new(3, 0), &Table).expect("a write moves");
    let both = read.seq(write);
    assert_eq!(both.into_combinator().effects(&Table), Effects::READS_HEAP | Effects::WRITES_HEAP);
    let call = Term::<CallSig, Start, Next<Start>>::call(FunctionId::from_raw(1));
    assert_eq!(call.into_combinator().effects(&Table), CallSig::EFFECTS);
    let looped = Term::<Reads>::leaf(RowRef::new(4, 0), &Table).map(|body| Term::loop_(Trip::Fixed(2), body));
    assert_eq!(looped.expect("loop").into_combinator().effects(&Table), Effects::READS_HEAP | Effects::CONTROL);
    assert_eq!(<Control as EffectSet>::EFFECTS, Effects::CONTROL);
}

#[test]
fn a_swap_exists_for_epoch_keeping_commuting_signatures() {
    let pure = Term::<Pure>::leaf(RowRef::new(1, 0), &Table).expect("a pure row");
    let read = Term::<Reads>::leaf(RowRef::new(4, 0), &Table).expect("a read");
    let swapped = swap(read, pure);
    assert_eq!(swapped.into_combinator().effects(&Table), Effects::READS_HEAP);
    let again = Term::<Reads>::leaf(RowRef::new(4, 0), &Table).expect("a read");
    let read_again = Term::<Reads>::leaf(RowRef::new(4, 0), &Table).expect("a read");
    assert_eq!(swap(again, read_again).into_combinator().effects(&Table), Effects::READS_HEAP);
}

#[test]
fn the_typed_swap_agrees_with_commutes_with() {
    assert!(Pure::EFFECTS.commutes_with(Writes::EFFECTS));
    assert!(Reads::EFFECTS.commutes_with(Pure::EFFECTS));
    assert!(Reads::EFFECTS.commutes_with(Reads::EFFECTS));
    assert!(!Reads::EFFECTS.commutes_with(Writes::EFFECTS));
}

#[test]
fn classify_keeps_a_residual_exact_only_without_exits() {
    use crate::residual::{Either, ExitClass, Residual, ResidualExit};
    assert!(matches!(Residual::classify((), Vec::new()), Either::Left(_)));
    for class in [ExitClass::Guard, ExitClass::Status, ExitClass::Miss] {
        assert!(matches!(Residual::classify((), vec![ResidualExit::new(class)]), Either::Right(_)));
    }
}

#[test]
fn effects_are_a_bounded_lattice() {
    assert_laws(&[Effects::PURE, Effects::READS_HEAP, Effects::WRITES_HEAP, Effects::MAY_THROW, Effects::CONTROL]);
}

#[test]
fn effects_join_is_a_semilattice_and_commuting_is_symmetric() {
    let rows = [
        Effects::PURE,
        Effects::READS_HEAP,
        Effects::WRITES_HEAP,
        Effects::MAY_EXIT,
        Effects::read_region(Effects::FRAME),
        Effects::write_region(5),
        Effects::ANY,
    ];
    for a in rows {
        assert_eq!(a.union(a), a);
        for b in rows {
            assert_eq!(a.commutes_with(b), b.commutes_with(a));
            for c in rows {
                assert_eq!(a.union(b).union(c), a.union(b.union(c)));
            }
        }
    }
}
