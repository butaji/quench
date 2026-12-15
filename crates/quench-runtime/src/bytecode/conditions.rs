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
