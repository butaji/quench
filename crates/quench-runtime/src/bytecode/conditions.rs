//! A condition consumes only truth. Its leaves emit the language's tests,
//! and its logical operators route those tests without producing values.

use super::Pc;

/// Most tests have one outgoing jump, and a simple conjunction has two.
pub type ConditionExits = smallvec::SmallVec<[Pc; 2]>;

pub enum Test<'a, E> {
    Leaf,
    Inner(&'a E),
    Not(&'a E),
    And(&'a E, &'a E),
    Or(&'a E, &'a E),
}

pub trait ConditionCompiler<E> {
    fn test_form(value: &E) -> Test<'_, E>;
    /// The exit of a comparison the front end fuses with its jump, or `None` where it does not.
    fn comparison_exit(&mut self, _value: &E) -> Option<Pc> {
        None
    }
    fn truth_jump(&mut self, value: &E, when: bool) -> Pc;
    /// Whether the leaf `value` is always the Boolean of its own truth: a comparison.
    fn boolean_leaf(_value: &E) -> bool {
        false
    }
    fn unconditional_jump(&mut self) -> Pc;
    fn patch_test(&mut self, jump: Pc);

    fn patch_exits(&mut self, exits: &[Pc]) {
        for &jump in exits {
            self.patch_test(jump);
        }
    }

    /// Comparisons branch on false. To branch on true, skip a jump
    /// instead of negating the relation (unordered Numbers, metamethods).
    fn test_leaf(&mut self, value: &E, when: bool) -> Pc {
        let Some(skip) = self.comparison_exit(value) else {
            return self.truth_jump(value, when);
        };
        if !when {
            return skip;
        }
        let taken = self.unconditional_jump();
        self.patch_test(skip);
        taken
    }

    /// Whether every value `value` takes is the Boolean of its truth: a comparison leaf (`boolean_leaf`), a
    /// negation, or a conjunction or disjunction of such. Its value is then its condition's two exits.
    fn boolean_test(value: &E) -> bool
    where
        Self: Sized,
    {
        match Self::test_form(value) {
            Test::Leaf => Self::boolean_leaf(value),
            Test::Inner(inner) => Self::boolean_test(inner),
            Test::Not(_) => true,
            Test::And(left, right) | Test::Or(left, right) => Self::boolean_test(left) && Self::boolean_test(right),
        }
    }

    /// The value of a `boolean_test` as its condition's exits, each loading its Boolean (`load`): its leaves branch
    /// as conditions do and none materializes its comparison.
    fn boolean_value(&mut self, value: &E, mut load: impl FnMut(&mut Self, bool))
    where
        Self: Sized,
    {
        let exits = self.condition_exits(value, false);
        load(self, true);
        let end = self.unconditional_jump();
        self.patch_exits(&exits);
        load(self, false);
        self.patch_test(end);
    }

    /// The value of `left && right` (`short` false) or `left || right` (`short` true) whose `left` is a
    /// `boolean_test`: where `left` short-circuits, its value is the Boolean `short` (`load`), so its
    /// condition's exits load that constant and its fall-through takes `right` (`rest`); `left` itself is
    /// never materialized.
    fn boolean_left_value(
        &mut self,
        left: &E,
        short: bool,
        mut load: impl FnMut(&mut Self, bool),
        rest: impl FnOnce(&mut Self),
    ) where
        Self: Sized,
    {
        let exits = self.condition_exits(left, short);
        rest(self);
        let end = self.unconditional_jump();
        self.patch_exits(&exits);
        load(self, short);
        self.patch_test(end);
    }

    /// Jump on `when`, otherwise fall through. A short-circuit edge
    /// either exits the entire condition or skips just the right operand.
    fn condition_exits(&mut self, value: &E, when: bool) -> ConditionExits {
        let (left, right, short) = match Self::test_form(value) {
            Test::Leaf => return smallvec::smallvec![self.test_leaf(value, when)],
            Test::Inner(inner) => return self.condition_exits(inner, when),
            Test::Not(inner) => return self.condition_exits(inner, !when),
            Test::And(left, right) => (left, right, false),
            Test::Or(left, right) => (left, right, true),
        };
        let mut early = self.condition_exits(left, short);
        let later = self.condition_exits(right, when);
        if short == when {
            early.extend(later);
            early
        } else {
            self.patch_exits(&early);
            later
        }
    }
}
