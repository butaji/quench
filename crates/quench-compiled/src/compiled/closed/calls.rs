//! The call plan of a closed call row (`ClosedPlans::call_plan`), and the declared-type test the frame emits in the row
//! that makes the call. The row class is `base_region::call_plan::choose_direct`, the planning the b-jit chooses its calls
//! by, over the solve's call target as its fact source (`SolvedTarget`). The test is the solve's `EdgeCheck` of the
//! call's argument, emitted as the shared guard rows (`closed_code`). The call itself is the caller's (`Stepped::Call`).
use super::frame::ClosedFrame;
use super::*;
use crate::compiled::base_region::call_plan::{CallSource, Choice, Declined, choose_direct};
use quench_facts::host_edges::HostEdge;
use quench_runtime::staged::edge_checks::{EdgeCheck, EdgeTest, edge_cond};

/// The solve's call target of a closed call, as the fact source of its row class. A direct call declines nothing: a
/// closed function has no entry cell to check, and takes any number of arguments.
pub struct SolvedTarget;

impl CallSource for SolvedTarget {
    fn declined(&self, _argc: u16) -> Option<Declined> {
        None
    }
}

/// A closed call's plan, which its row reads (`ClosedPlans::call_plan`): the edge test the solve proves of it, if any.
pub struct CallPlan {
    pub edge: Option<EdgeCheck>,
}

/// What a call row left for the caller: the call to realize (`Invoke`), or nothing more where the row's edge test always
/// raises, which ends the row (`Raised`).
#[derive(Clone, Copy)]
pub(super) enum Called {
    Invoke(staged::Invocation),
    Raised,
}

/// Whether a call's edge test passes, or always raises.
enum Tested {
    Passed,
    Raised,
}

impl<H: Homes> ClosedFrame<'_, '_, H> {
    /// The call `site` the row decoded, once the plan's edge test of it passes. `None` where the frame cannot emit the plan.
    pub(super) fn guarded_call(&mut self, stage: &mut Emit<'_, '_>, site: &staged::Invocation) -> Option<Called> {
        let plans = self.plans;
        let Some(plan) = plans.call_plan.as_ref() else {
            return Some(Called::Invoke(*site));
        };
        let argc = site.arguments.count();
        if choose_direct(argc, Some(&SolvedTarget)) != Choice::Direct {
            return None;
        }
        let Some(guard) = plan.edge.as_ref() else {
            return Some(Called::Invoke(*site));
        };
        match self.edge_test(stage, site, guard)? {
            Tested::Passed => Some(Called::Invoke(*site)),
            Tested::Raised => Some(Called::Raised),
        }
    }

    /// The solve's test of the call's tested argument, at its register's representation: passes where the word is one of
    /// the test's constants; raises at once where no value of that representation holds the declared languages.
    fn edge_test(&mut self, stage: &mut Emit<'_, '_>, site: &staged::Invocation, guard: &EdgeCheck) -> Option<Tested> {
        let (register, rep) = self.homes.checked_argument(site.arguments, guard.argument())?;
        match guard.test(rep) {
            EdgeTest::Holds => Some(Tested::Passed),
            EdgeTest::Never => self.raise_type_error(stage).map(|()| Tested::Raised),
            EdgeTest::Untested => None,
            test => self.guard_word(stage, register, &test).map(|()| Tested::Passed),
        }
    }

    /// Continues where the word of `register` passes `test` (`WordIn` or `ClassIn`), else raises the TypeError on a cold path.
    fn guard_word(&mut self, stage: &mut Emit<'_, '_>, register: Register, test: &EdgeTest) -> Option<()> {
        let (value, from) = self.operand(stage, Operand::register(register))?;
        let word = convert(stage.builder, value, from, Rep::Word).ok()?;
        let passes = edge_cond(stage, test, word)?;
        let (pass, fail) = (stage.builder.create_block(), closed_code::cold_block(stage.builder));
        closed_code::branch(stage.builder, passes, pass, fail);
        stage.builder.switch_to_block(fail);
        self.raise_type_error(stage)?;
        stage.builder.switch_to_block(pass);
        Some(())
    }

    /// Raises the TypeError of a failed edge test: the type-error edge, which never returns.
    fn raise_type_error(&mut self, stage: &mut Emit<'_, '_>) -> Option<()> {
        self.edge_call(stage, HostEdge::TypeError, &[])?;
        closed_code::unreachable(stage.builder);
        Some(())
    }
}

