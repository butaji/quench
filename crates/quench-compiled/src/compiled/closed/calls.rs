//! The call plan of a closed call row (`ClosedPlans::call_plan`), and the declared-type test the frame emits in the row
//! that makes the call. The row class is `base_region::call_plan::choose_direct`, the planning the b-jit chooses its calls
//! by, over the solve's call target as its fact source (`SolvedTarget`). The test is the solve's `EdgeCheck` of the
//! call's argument, emitted as the shared guard rows (`closed_code`). The call itself is emitted in the row (`direct.rs`).
use super::frame::ClosedFrame;
use super::*;
use crate::compiled::base_region::call_plan::{CallSource, Choice, Declined, choose_direct};
use super::edges::EdgeEmitter;
use quench_runtime::staged::lifetime::{Passable, Ticket};
use quench_runtime::bytecode::Register;
use quench_facts::host_edges::HostEdge;
use quench_runtime::staged::edge_checks::{EdgeCheck, EdgeTest};
use quench_runtime::staged::error_class::CLASS_WORD;
use quench_runtime::staged::sealed::{Held, Place};

/// The solve's call target of a closed call, as the fact source of its row class. A direct call declines nothing: a
/// closed function has no entry cell to check, and takes any number of arguments.
pub struct SolvedTarget;

impl CallSource for SolvedTarget {
    fn declined(&self, _argc: u16) -> Option<Declined> {
        None
    }
}

/// The declared-type test the solve proves of a call (`EdgeCheck`), with the representation each register holds before
/// the call (`None` where no single representation holds it, so the test is refused).
pub struct EdgeGuard {
    pub check: EdgeCheck,
    pub reps: Vec<Option<Rep>>,
}

/// Where a direct call's `this` word comes from.
#[derive(Clone, Copy)]
pub enum Receiving {
    /// A register's record, passed under its `Passable`.
    Register(Register, Ticket<Passable>),
    /// A record the construction makes (`Receiver::Allocated`), passed under its `Passable`.
    Record(ir::Value, Ticket<Passable>),
    /// The frame's own `this`, passed raw.
    This,
    /// The absent word (`undefined`).
    Absent,
}

/// What a direct call defines as its result: the callee's return, the frame's `this` (a `super(...)`), or the record the
/// construction makes (`Receiver::Allocated`), which the callee's return does not replace.
#[derive(Clone, Copy)]
pub enum Answer {
    Returned,
    This,
    Record(ir::Value),
}

/// The call a row makes with no callee to run: a record the `Array` construction or Error record makes (`Record`), or the
/// frame's `this` an Error base's `super(...)` tags (`This`). The message the record holds is written to it.
#[derive(Clone, Copy)]
pub enum Made {
    Record(ir::Value),
    This,
}

/// An argument a direct call passes: its register, the representation the callee takes it in, and the `Passable` its word
/// may leave the activation under.
#[derive(Clone, Copy)]
pub struct Argument {
    pub register: Register,
    pub rep: Rep,
    pub passable: Ticket<Passable>,
}

/// A direct call the closed row realizes (`CallPlan::direct`): the callee's ABI, how its `this` and arguments pass, and
/// what it defines as its result (`answer`).
pub struct DirectCall {
    pub number: u32,
    pub params: Vec<ir::Type>,
    pub returns: Vec<ir::Type>,
    pub return_rep: Option<Rep>,
    pub noreturn: bool,
    pub takes_this: bool,
    pub receiver: Receiving,
    pub arguments: Vec<Argument>,
    pub result: Register,
    pub answer: Answer,
}

/// A closed call's plan, which its row reads (`ClosedPlans::call_plan`): the edge test the solve proves of it, if any, and
/// what the row realizes: a direct call, or the record or `this` it makes (`made`).
pub struct CallPlan {
    pub edge: Option<EdgeGuard>,
    pub direct: Option<DirectCall>,
    pub made: Option<Made>,
}

/// A closed function a call of it is realized by: its module number, its ABI parameter and result types, the representation
/// its result takes in a home, and whether it never returns normally (a call of it ends the row in `unreachable`).
pub struct Callee<'a> {
    pub number: u32,
    pub params: &'a [ir::Type],
    pub returns: &'a [ir::Type],
    pub return_rep: Option<Rep>,
    pub noreturn: bool,
}

/// The caller's direct calls of closed functions (the image's declared bodies), which the closed frame reaches only through
/// this: it passes the call's words and takes its results, under the caller's handler where the call may throw.
pub trait CallEmitter {
    fn invoke(&self, builder: &mut Builder<'_>, callee: &Callee<'_>, arguments: &[ir::Value]) -> Vec<ir::Value>;
}

/// The caller's emitters a closed frame calls through: its host edges and its direct calls. Both are absent where the frame
/// has no caller (a closed row answered alone, with no image).
#[derive(Default, Clone, Copy)]
pub struct Emitters<'a> {
    pub edges: Option<&'a dyn EdgeEmitter>,
    pub calls: Option<&'a dyn CallEmitter>,
}

/// What a call row realized: the call it emitted (`Done`, whether control falls into the next instruction), or nothing
/// more where the row's edge test always raises, which ends the row (`Raised`).
#[derive(Clone, Copy)]
pub(super) enum Called {
    Done { falls: bool },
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
        let plan = plans.call_plan.as_ref()?;
        let argc = u16::try_from(self.homes.call_registers(site.arguments)?.len()).ok()?;
        if choose_direct(argc, Some(&SolvedTarget)) != Choice::Direct {
            return None;
        }
        let Some(guard) = plan.edge.as_ref() else {
            return self.dispatch(stage, site, plan);
        };
        match self.edge_test(stage, site, guard)? {
            Tested::Passed => self.dispatch(stage, site, plan),
            Tested::Raised => Some(Called::Raised),
        }
    }

    /// The call the plan realizes in the row: its record or `this` (`made`), else its direct call. `None` where the plan
    /// realizes neither, which the driver refuses.
    fn dispatch(&mut self, stage: &mut Emit<'_, '_>, site: &staged::Invocation, plan: &CallPlan) -> Option<Called> {
        match (plan.made, plan.direct.as_ref()) {
            (Some(made), _) => self.made_call(stage, site.result, made),
            (None, Some(direct)) => self.direct_call(stage, direct),
            (None, None) => None,
        }
    }

    /// The solve's test of the call's tested argument, at its register's representation: passes where the word is one of
    /// the test's constants; raises at once where no value of that representation holds the declared languages.
    fn edge_test(&mut self, stage: &mut Emit<'_, '_>, site: &staged::Invocation, guard: &EdgeGuard) -> Option<Tested> {
        let registers = self.homes.call_registers(site.arguments)?;
        let register = *registers.get(usize::from(guard.check.argument()))?;
        let rep = (*guard.reps.get(usize::from(register))?)?;
        match guard.check.test(rep) {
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
        let builder = &mut *stage.builder;
        let (pass, fail) = (builder.create_block(), closed_code::cold_block(builder));
        match test {
            EdgeTest::WordIn(words) => word_in(builder, word, words, (pass, fail)),
            EdgeTest::ClassIn { nullish, classes } => class_in(builder, word, nullish, classes, (pass, fail)),
            EdgeTest::Holds | EdgeTest::Never | EdgeTest::Untested => return None,
        }
        builder.switch_to_block(fail);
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

/// Branches to `pass` where `word` is one of `words` (a chain of compares, the last one to `fail`), else to `fail`.
fn word_in(builder: &mut Builder<'_>, word: ir::Value, words: &[i64], (pass, fail): (ir::Block, ir::Block)) {
    let Some((last, rest)) = words.split_last() else {
        closed_code::jump(builder, fail, &[]);
        return;
    };
    for &bits in rest {
        let is = closed_code::word_is(builder, word, bits);
        let next = builder.create_block();
        closed_code::branch(builder, is, pass, next);
        builder.switch_to_block(next);
    }
    let is = closed_code::word_is(builder, word, *last);
    closed_code::branch(builder, is, pass, fail);
}

/// Branches to `pass` where `word` is one of `nullish`, or a record whose class word is one of `classes`, else to `fail`.
/// A record is read only past the null test, so its class word is in memory.
fn class_in(
    builder: &mut Builder<'_>,
    word: ir::Value,
    nullish: &[i64],
    classes: &[i64],
    (pass, fail): (ir::Block, ir::Block),
) {
    let (records, absent) = (builder.create_block(), builder.create_block());
    closed_code::branch_on_nullish(builder, word, records, absent);
    builder.switch_to_block(absent);
    word_in(builder, word, nullish, (pass, fail));
    builder.switch_to_block(records);
    let class_word = closed_code::field_read(builder, word, Place::word(CLASS_WORD, Held::Word));
    let arms: Vec<(u32, ir::Block)> = classes.iter().map(|&class| (class as u32, builder.create_block())).collect();
    closed_code::dispatch(builder, class_word, &arms, fail);
    for (_, arm) in arms {
        builder.switch_to_block(arm);
        closed_code::jump(builder, pass, &[]);
    }
}
