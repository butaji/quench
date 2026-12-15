//! Optics: a `Lens<S, A>` focuses a part `A` of a state `S` through `get` and `put`. Frame slots, heap fields and a
//! deopt's frame map are lenses over this one trait, and `assert_lens_laws` checks the laws on samples.
//!
//! `get` takes the state mutably because a host's registers are read through its runner (`Slots::load`), which may
//! need `&mut`. Reading must still leave the state as `S`'s equality sees it.

use std::fmt::Debug;
use std::marker::PhantomData;

/// A lens from `S` to `A`: `get` reads the focus, `put` writes it back into the state.
pub trait Lens<S, A> {
    fn get(&self, s: &mut S) -> A;
    fn put(&self, s: &mut S, a: A);
}

/// `Lens<S, B>` (the outer, `L1`) after `Lens<B, A>` (the inner, `L2`): focuses `A` inside `B` inside `S`.
pub struct Compose<B, L1, L2>(pub L1, pub L2, pub PhantomData<B>);

impl<S, B, A, L1: Lens<S, B>, L2: Lens<B, A>> Lens<S, A> for Compose<B, L1, L2> {
    fn get(&self, s: &mut S) -> A {
        let mut b = self.0.get(s);
        self.1.get(&mut b)
    }

    fn put(&self, s: &mut S, a: A) {
        let mut b = self.0.get(s);
        self.1.put(&mut b, a);
        self.0.put(s, b);
    }
}

/// Checks the three lens laws on every sample. Each sample is a state and a focus value. GetPut is `put(s, get(s)) == s`,
/// PutGet is `get(put(s, a)) == a`, and PutPut is `put(put(s, a1), a2) == put(s, a2)` over every pair of focus values the
/// samples hold. Panics naming the law and the state that breaks it.
pub fn assert_lens_laws<S, A, L>(lens: &L, samples: &[(S, A)])
where
    S: Clone + Eq + Debug,
    A: Clone + Eq + Debug,
    L: Lens<S, A>,
{
    get_put(lens, samples);
    put_get(lens, samples);
    put_put(lens, samples);
}

fn get_put<S, A, L: Lens<S, A>>(lens: &L, samples: &[(S, A)])
where
    S: Clone + Eq + Debug,
{
    for (s, _) in samples {
        let mut state = s.clone();
        let a = lens.get(&mut state);
        lens.put(&mut state, a);
        assert!(state == *s, "GetPut: put(s, get(s)) != s for s = {s:?}");
    }
}

fn put_get<S, A, L: Lens<S, A>>(lens: &L, samples: &[(S, A)])
where
    S: Clone + Debug,
    A: Clone + Eq + Debug,
{
    for (s, a) in samples {
        let mut state = s.clone();
        lens.put(&mut state, a.clone());
        let back = lens.get(&mut state);
        assert!(back == *a, "PutGet: get(put(s, {a:?})) = {back:?} for s = {s:?}");
    }
}

fn put_put<S, A, L: Lens<S, A>>(lens: &L, samples: &[(S, A)])
where
    S: Clone + Eq + Debug,
    A: Clone + Debug,
{
    for (s, a1) in samples {
        for (_, a2) in samples {
            let mut twice = s.clone();
            lens.put(&mut twice, a1.clone());
            lens.put(&mut twice, a2.clone());
            let mut once = s.clone();
            lens.put(&mut once, a2.clone());
            assert!(twice == once, "PutPut: put(put(s, a1), a2) != put(s, a2) for s = {s:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first component of a pair: a lens.
    struct First;

    impl Lens<(u8, u8), u8> for First {
        fn get(&self, s: &mut (u8, u8)) -> u8 {
            s.0
        }

        fn put(&self, s: &mut (u8, u8), a: u8) {
            s.0 = a;
        }
    }

    /// The first component of a nested pair, a lens whose focus is itself a pair.
    struct Inner;

    impl Lens<((u8, u8), u8), (u8, u8)> for Inner {
        fn get(&self, s: &mut ((u8, u8), u8)) -> (u8, u8) {
            s.0
        }

        fn put(&self, s: &mut ((u8, u8), u8), a: (u8, u8)) {
            s.0 = a;
        }
    }

    /// A map that drops every write: GetPut holds, PutGet does not.
    struct Ignores;

    impl Lens<(u8, u8), u8> for Ignores {
        fn get(&self, s: &mut (u8, u8)) -> u8 {
            s.0
        }

        fn put(&self, _: &mut (u8, u8), _: u8) {}
    }

    fn pairs() -> Vec<((u8, u8), u8)> {
        vec![((0, 0), 0), ((1, 2), 5), ((3, 4), 3)]
    }

    #[test]
    fn a_projection_satisfies_the_lens_laws() {
        let samples: Vec<((u8, u8), u8)> = pairs();
        assert_lens_laws(&First, &samples);
    }

    #[test]
    fn a_composition_of_lenses_satisfies_the_lens_laws() {
        let nested = vec![(((1, 2), 3), 9), (((4, 5), 6), 0), (((7, 8), 9), 4)];
        assert_lens_laws(&Compose(Inner, First, PhantomData), &nested);
    }

    #[test]
    fn composition_focuses_the_inner_component_of_the_outer_focus() {
        let mut state = ((1, 2), 3);
        assert_eq!(Compose(Inner, First, PhantomData).get(&mut state), 1);
        Compose(Inner, First, PhantomData).put(&mut state, 7);
        assert_eq!(state, ((7, 2), 3));
    }

    #[test]
    #[should_panic(expected = "PutGet")]
    fn a_lens_that_drops_its_writes_breaks_put_get() {
        assert_lens_laws(&Ignores, &pairs());
    }
}
